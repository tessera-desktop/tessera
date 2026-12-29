use super::*;

impl CompositorRuntime<'_> {
    /// Drain domain lifecycle controls, observation requests, and cleanup
    /// lanes. Returns `true` when disconnect and discard lanes fully drained
    /// so actor actions preserve revocation ordering.
    pub(super) fn drain_interaction_domain_queues(&mut self) -> bool {
        self.publish_stream_status();
        for index in 0.. {
            let Some(request) = self.ingress.interaction_domain_control_rx.take(index) else {
                break;
            };
            if !request.reply.admit() {
                request.reply.send(Err("request admission expired".into()));
                continue;
            }
            let committed_action = request.action.clone();
            let before_revision = self.server.interaction_domain_revision();
            let allowed_while_locked = match &request.action {
                tessera_protocol::InteractionDomainAction::Revoke { .. } => true,
                tessera_protocol::InteractionDomainAction::Transact { mutations, .. } => {
                    !mutations.is_empty()
                        && mutations.iter().all(|mutation| {
                            matches!(
                            mutation,
                            tessera_authority::interaction_domain::InteractionDomainMutation::SetState {
                                state:
                                    tessera_authority::interaction_domain::InteractionDomainState::Paused,
                                ..
                            }
                        )
                        })
                }
                tessera_protocol::InteractionDomainAction::Create { .. }
                | tessera_protocol::InteractionDomainAction::TransferWorkspace { .. } => false,
            };
            let result = if self.server.session_locked() && !allowed_while_locked {
                Err("session is locked".into())
            } else {
                self.commit_domain_request(request.actor.as_ref(), request.action)
            };
            if result.is_ok() {
                // Every observation carries the global Interaction Domain authority
                // revision. Revoke all outstanding leases at the same commit
                // boundary instead of retaining tokens that can only fail.
                self.interaction_domains.observations.discard_all();
                // This path updates the interaction domain snapshot and `last_interaction_domain_revision`
                // ahead of the presentation fanout, so the signed revision
                // compare cannot see the change; flag the chrome explicitly.
                self.damage.mark_chrome_dirty();
                for interaction_domain in interaction_domains_explicitly_stopped(&committed_action)
                {
                    self.interaction_domains
                        .automatically_paused_interaction_domains
                        .remove(&interaction_domain);
                }
                let invalidated = interaction_domain_action_invalidates_capture(&committed_action);
                if !invalidated.is_empty() {
                    self.capture.capture_worker.invalidate_security_context();
                    if let Some(pending) = self
                        .interaction_domains
                        .pending_interaction_domain_capture
                        .take_if(|pending| {
                            invalidated.contains(&pending.context.interaction_domain)
                        })
                    {
                        refuse_capture_target(
                            &self.capture.capture_worker,
                            CaptureTarget::InteractionDomainReply {
                                context: pending.context,
                                reply: pending.reply,
                            },
                            "Interaction Domain authority changed before capture completed".into(),
                            &self.journal,
                            &self.ipc,
                        );
                    }
                }
                if let tessera_protocol::InteractionDomainAction::Revoke {
                    interaction_domain,
                    ..
                } = &committed_action
                {
                    self.interaction_domains
                        .interaction_domain_render_targets
                        .remove(interaction_domain);
                }
                self.interaction_domains
                    .interaction_domain_processes
                    .apply_committed_action(&committed_action);
                let snapshot = self.server.interaction_domain_snapshot();
                self.interaction_domains.last_interaction_domain_revision = Some(snapshot.revision);
                self.live.set_interaction_domains(snapshot.clone());
                self.shell.set_interaction_domains(snapshot.clone());
                if let Some(ipc) = &self.ipc {
                    ipc.broadcast(tessera_protocol::Event::InteractionDomainsChanged {
                        revision: snapshot.revision,
                    });
                }
            }
            let after_revision = self.server.interaction_domain_revision();
            let effect = match &result {
                Ok(_) => tessera_protocol::Effect::Applied,
                Err(reason) => tessera_protocol::Effect::Refused {
                    reason: reason.clone(),
                },
            };
            journal_mutation_effect_and_broadcast(
                &self.journal,
                &self.ipc,
                self.start.elapsed().as_millis() as u64,
                request.origin,
                tessera_protocol::JournalMutation::InteractionDomain {
                    action: committed_action,
                    before_revision,
                    after_revision,
                },
                effect,
            );
            request.reply.send(result);
        }
        for index in 0.. {
            let Some(request) = self.ingress.interaction_domain_observe_rx.take(index) else {
                break;
            };
            let result = if std::time::Instant::now() >= request.deadline {
                Err("observation request expired before scheduling".into())
            } else if let Err(error) = self.live.revalidate_actor_session(&request.actor) {
                Err(error)
            } else if self.server.session_locked() || !self.host.is_active() {
                Err("session is locked or inactive".into())
            } else {
                self.server
                    .interaction_domain_observation_snapshot(request.interaction_domain)
                    .map_err(|error| error.to_string())
                    .and_then(|snapshot| {
                        let scene = self.server.interaction_domain_directed_scene_snapshot(
                            request.interaction_domain,
                            None,
                        );
                        let view_cursor = self.live.actor_view_cursor(
                            request.actor.principal.as_ref(),
                            request.interaction_domain,
                        );
                        self.interaction_domains.observations.issue_with_scene(
                            request.actor,
                            snapshot,
                            Some(scene),
                            view_cursor,
                            request.max_observations,
                        )
                    })
            };
            let issued_token = result
                .as_ref()
                .ok()
                .map(|observation| observation.token.clone());
            if request.reply.send(result).is_err()
                && let Some(token) = issued_token
            {
                self.interaction_domains.observations.discard(&token);
            }
        }
        // Drain disconnects and handoff revocations after observations: if an observe request and
        // EOF were queued in the same iteration, the just-issued token is
        // revoked before any action request can consume it.
        // Expiry also produces disconnect notices on this thread. That
        // sender must be able to enqueue while the frame loop owns the inbox.
        let mut disconnects_drained = false;
        for _ in 0..super::frame_mailbox::PER_ITERATION {
            let Ok(conn_id) = self.ingress.actor_cleanup_rx.try_recv() else {
                disconnects_drained = true;
                break;
            };
            self.interaction_domains
                .observations
                .discard_connection(conn_id);
            let returns = self.server.physical_handoffs_for_connection(conn_id);
            if !returns.is_empty() {
                self.reclaim_groups(&returns, tessera_protocol::Origin::Internal);
            }
        }
        if !disconnects_drained {
            super::super::capture::signal_completion(&self.capture.capture_worker.wake_handle());
        }
        let discards_drained = self
            .ingress
            .observation_discard_rx
            .drain_cleanup(|request| {
                self.interaction_domains
                    .observations
                    .discard_for_actor(&request.actor, &request.token);
            });
        disconnects_drained && discards_drained
    }

    /// Called only on the frame thread. IPC can end or pause a desktop
    /// reservation concurrently, but only this thread can start one.
    fn commit_domain_request(
        &mut self,
        actor: Option<&ActorBinding>,
        action: tessera_protocol::InteractionDomainAction,
    ) -> Result<tessera_protocol::InteractionDomainActionResult, String> {
        use tessera_authority::interaction_domain::{
            HUMAN_INTERACTION_DOMAIN, InteractionDomainMutation as Mutation,
            InteractionDomainMutationResult,
        };
        use tessera_protocol::{InteractionDomainAction as Action, InteractionDomainActionResult};
        if let Some(actor) = actor {
            self.live.revalidate_actor_session(actor)?;
        }
        let check_domain = |domain| {
            if let Some(actor) = actor {
                self.server
                    .validate_physical_recipient(domain, actor.connection_id)?;
            }
            Ok::<(), String>(())
        };
        let mut acquires = false;
        match &action {
            Action::Create { .. } => {}
            Action::Revoke {
                interaction_domain,
                fallback,
                ..
            } => {
                if *fallback != HUMAN_INTERACTION_DOMAIN {
                    return Err("return control to the human seat before another handoff".into());
                }
                check_domain(*interaction_domain)?;
            }
            Action::TransferWorkspace { mutations, .. } | Action::Transact { mutations, .. } => {
                if matches!(action, Action::TransferWorkspace { .. }) && actor.is_none() {
                    return Err("workspace handoff requires a paired connection".into());
                }
                self.server.validate_physical_handoff(mutations)?;
                for mutation in mutations {
                    match mutation {
                        Mutation::TransferWindow { window, target, .. } => {
                            if let Some(actor) = actor
                                && !self
                                    .server
                                    .physical_input_permitted(*window, actor.connection_id)
                            {
                                return Err("physical group belongs to another connection".into());
                            }
                            if *target != HUMAN_INTERACTION_DOMAIN {
                                check_domain(*target)?;
                                acquires = true;
                            }
                        }
                        Mutation::ConfigureOutput {
                            interaction_domain, ..
                        }
                        | Mutation::SetState {
                            interaction_domain, ..
                        }
                        | Mutation::SetObserver {
                            interaction_domain, ..
                        } => check_domain(*interaction_domain)?,
                    }
                }
            }
        }
        if acquires {
            if let Some(actor) = actor {
                self.live.revalidate_handoff(actor, &action)?;
            }
            self.live
                .desktop_lease
                .lock()
                .map_err(|_| "desktop unavailable")?
                .check_delegation(std::time::Instant::now())?;
        }
        let subject = actor
            .and_then(|a| a.principal.as_deref())
            .map(str::to_owned);
        let result = apply_interaction_domain_action(self.server, subject, action)?;
        if let (Some(actor), InteractionDomainActionResult::TransactionCommitted { receipt }) =
            (actor, &result)
        {
            for operation in &receipt.results {
                if let InteractionDomainMutationResult::Transferred { receipt } = operation
                    && receipt.to != HUMAN_INTERACTION_DOMAIN
                {
                    self.server
                        .bind_physical_handoff(receipt.group, actor.connection_id);
                }
            }
        }
        Ok(result)
    }
}
