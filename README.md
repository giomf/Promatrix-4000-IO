# Promatix-4000-IO

8-output / 7-input digital IO board (RP2040-based) with USB serial control.

* `PCB/` – KiCad hardware design.
* `promatrix-firmware/` – Rust firmware (Embassy), see `promatrix-firmware/README.md`.
* `promatrix-protocol/` – wire protocol shared between firmware and `promatrix-io`.
* `promatrix-io/` – host-side Rust library + `promatrix-io` CLI, see `promatrix-io/README.md`.
* `promatrix-trigger/` – switches the AM03127 LED display pages on input changes, see below.

Enter the Nix dev shell (`nix develop`) for the pinned toolchain and tools
used by all three Rust crates.

## Display pages (`promatrix-trigger`)

The board's inputs are wired 1:1 to the outputs of the SAA control unit (Sprachalarmanlage, voice alarm system) (OUT n = In n).
All timers (alarm 20 min, gate and doorbell 10 s) run in the SAA.

### Inputs

| OUT | Name | Meaning |
|---|---|---|
| 2 | Alarm system (Alarmanlage) | Alarm system armed |
| 3 | Alarm | Alarm |
| 4 | Alarm accepted | Alarm accepted |
| 5 | Doorbell (Türklingel) | Doorbell (10 s) |
| 6 | Gate moving (Tor fährt) | Gate moving (10 s) |

On an alarm OUT 3 goes on. When the alarm is accepted, OUT 4 goes on and
about 1 s later OUT 3 goes off. So an alarm is active while OUT 3 or OUT 4 is
on, and over when both are off. The trigger does not wait for anything: it
just follows the levels.

### Pages

The page depends only on the current input levels. On every input change,
the matching row with the highest priority (1 = highest) wins:

| Page | Condition | Displays | Priority |
|---|---|---|---|
| **A** blank | OUT 2 on | all | 5 |
| **B** standard | otherwise | all | 6 |
| **C** alarm | OUT 3 on | all | 1 |
| **D** accepted alarm | OUT 4 on | all | 2 |
| **E** doorbell | OUT 5 on and OUT 2 off | all | 4 |
| **F** gate moving | OUT 6 on and OUT 2 off | 6 and 12 (hall) | 3 |

### Transitions

An alarm always runs A/B → C → (D →) A/B: D only comes from C, since OUT 4
only goes on while OUT 3 is on. C stays until OUT 3 goes off, even when OUT 4
is already on. Anything not listed leaves the page as it is.

```mermaid
stateDiagram-v2
    A: A blank
    B: B standard
    C: C alarm
    D: D accepted alarm
    E: E doorbell
    F: F gate moving (hall)

    A --> B: disarmed
    B --> A: armed
    A --> C: alarm
    B --> C: alarm
    E --> C: alarm
    F --> C: alarm
    C --> D: alarm off, accepted
    D --> C: alarm
    C --> A: alarm over, armed
    C --> B: alarm over, disarmed
    D --> A: alarm over, armed
    D --> B: alarm over, disarmed
    B --> E: doorbell
    E --> B: doorbell over
    E --> A: armed
    B --> F: gate moving
    E --> F: gate moving
    F --> B: gate stopped
    F --> E: gate stopped, doorbell ringing
    F --> A: armed
```

| From | When | To |
|---|---|---|
| **A** blank | Alarm system disarmed (OUT 2 off) | **B** |
| | Alarm (OUT 3 on) | **C** |
| **B** standard | Alarm system armed (OUT 2 on) | **A** |
| | Alarm (OUT 3 on) | **C** |
| | Doorbell (OUT 5 on) | **E** |
| | Gate moving (OUT 6 on), hall displays | **F** |
| **C** alarm | Alarm over (OUT 3 and OUT 4 off), system armed | **A** |
| | Alarm over (OUT 3 and OUT 4 off), system disarmed | **B** |
| | Alarm accepted (OUT 3 off, OUT 4 on) | **D** |
| **D** accepted alarm | Alarm over (OUT 4 off), system armed | **A** |
| | Alarm over (OUT 4 off), system disarmed | **B** |
| | Alarm (OUT 3 on) | **C** |
| **E** doorbell | Alarm system armed (OUT 2 on) | **A** |
| | Doorbell over (OUT 5 off) | **B** |
| | Alarm (OUT 3 on) | **C** |
| | Gate moving (OUT 6 on), hall displays | **F** |
| **F** gate moving | Alarm system armed (OUT 2 on) | **A** |
| | Gate stopped (OUT 6 off) | **B** |
| | Alarm (OUT 3 on) | **C** |
| | Gate stopped (OUT 6 off), doorbell still ringing | **E** |

### To verify on site

1. OUT 3 comes on only after the alarm tone, so page C appears 7–10 s late.
   Either that is acceptable, or the SAA switches OUT 3 on at the TME alarm.
