# Concept

This document describes what the Adroit client core is for and the ideas every
design decision rests on. It is rewritten in place as the concept evolves;
decisions built on it are recorded as ADRs.

## What it is

The state an Adroit client shows and the rules it changes by: the windows and
tabs, the tree of environments, places and sessions, the console's
conversation drawn from a session's events, the prompt, the pickers and
overlays, and the keys that move over all of it. It holds no UI and runs no
programs. A client draws this state and carries out the effects it asks for.

Adroit Desktop (Dioxus desktop) and Adroit Web (Dioxus web) share it.

## Who it is for

The authors of Adroit's clients.

## Principles

- **A pure state machine.** A message in, a new state and effects out. Nothing
  here waits, reads a clock, or touches the network or a file; the client
  does, and reports back as a message.
- **One state for every client.** What a window shows, and how it changes
  from the keys, is decided here once, so Desktop and Web cannot drift apart.
- **Moving is Vim's grammar.** Every part of the state is reached and acted on
  from the keys: motions over the conversation's turns, messages, tool calls
  and asks, operators on them, search and jumps back. Nothing requires the
  mouse.
- **The contract is adroit-link.** What a server says, and the data it
  carries, is defined in `adroit-app/adroit-link`. The state is built from it,
  never from a copy of it.
- **It builds for the browser.** Everything here builds for
  `wasm32-unknown-unknown`, so Web links the same code Desktop does.

## What it does not do

- Draw anything, or know which toolkit draws it.
- Speak to a server. The client opens the link and hands what arrives to the
  state as messages.
- Keep anything on disk. Settings files are read and written by the client.
