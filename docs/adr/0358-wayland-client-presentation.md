---
id: ADR-0358
title: "Shared Wayland client presentation"
status: accepted
date: 2026-12-28
scope: clients, rendering
superseded_by: null
negative_knowledge: true
---

# 0358. Shared Wayland client presentation

- Status: Accepted
- Date: 2026-12-28

## Context and problem statement

Shell, Settings, lock and the preview host each loaded Vulkan entry points
and constructed a Wayland surface on the Optics instance. Error handling
diverged. A failed canvas or UI allocation could strand a native surface,
and an early event-loop return could bypass explicit cleanup.

## Decision outcome

The optional `gpu` feature of `tessera-wl-client` owns Vulkan presentation
for these clients. A swapchain derives its display from the Wayland proxy,
retains the connection and GPU, and lends its surface and canvas together.
After waiting for outstanding GPU work it drops the canvas, Optics surface
and native surface in that order. The native handle has an owner as soon
as Vulkan returns it, including on partial construction.

Each client retains control of its Wayland role, viewport, frame scheduling,
damage and UI. Shell requests high queue priority through Optics device
features. The compositor keeps its separate device selection, dma-buf and
output policies. Event-loop and keyboard users can build without the GPU
feature.

## Consequences

A client must drop the swapchain before destroying its Wayland surface.
The device can serve several lock outputs. Dropping one waits for the whole
device, preserving the previous synchronization cost. Keep this work off
the normal resize path. Resize only when the rounded pixel extent changes.
