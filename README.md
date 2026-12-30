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
| 7 | Chief button (Wehrführer-Knopf) | Button on |

On an alarm OUT 3 goes on. When the alarm is accepted, OUT 4 goes on and
about 1 s later OUT 3 goes off. So an alarm is active while OUT 3 or OUT 4 is
on, and over when both are off. The trigger does not wait for anything: it
just follows the levels.

### Pages

The page depends only on the current input levels. On every input change,
the matching row with the highest priority (1 = highest) wins:

| Page | Condition | Displays | Priority |
|---|---|---|---|
| **A** blank | OUT 2 on | all | 6 |
| **B** standard | otherwise | all | 7 |
| **C, D** alarm | OUT 3 on | all | 1 |
| **E** accepted alarm | OUT 4 on | all | 2 |
| **G** doorbell | OUT 5 on and OUT 2 off | all | 4 |
| **Y** gate moving | OUT 6 on and OUT 2 off | 6 and 12 (hall) | 3 |
| **X** chief button | OUT 7 on and OUT 2 off | all | 5 |

During an alarm the panels play pages C and D in sequence. Page F is unused.

### Transitions

An alarm always runs A/B/X → C, D → (E →) A/B/X: E only comes from C, D, since
OUT 4 only goes on while OUT 3 is on. C, D stays until OUT 3 goes off, even
when OUT 4 is already on. Anything not listed leaves the page as it is.

```mermaid
stateDiagram-v2
    A: A blank
    B: B standard
    C: C, D alarm
    E: E accepted alarm
    G: G doorbell
    Y: Y gate moving (hall)
    X: X chief button

    A --> B: disarmed
    B --> A: armed
    A --> C: alarm
    B --> C: alarm
    G --> C: alarm
    Y --> C: alarm
    C --> E: alarm off, accepted
    E --> C: alarm
    C --> A: alarm over, armed
    C --> B: alarm over, disarmed
    E --> A: alarm over, armed
    E --> B: alarm over, disarmed
    B --> G: doorbell
    G --> B: doorbell over
    G --> A: armed
    B --> Y: gate moving
    G --> Y: gate moving
    Y --> B: gate stopped
    Y --> G: gate stopped, doorbell ringing
    Y --> A: armed
    B --> X: chief button on
    X --> B: button off
    X --> A: armed
    X --> G: doorbell
    X --> Y: gate moving
    X --> C: alarm
```

| From | When | To |
|---|---|---|
| **A** blank | Alarm system disarmed (OUT 2 off) | **B** |
| | Alarm (OUT 3 on) | **C, D** |
| **B** standard | Alarm system armed (OUT 2 on) | **A** |
| | Alarm (OUT 3 on) | **C, D** |
| | Doorbell (OUT 5 on) | **G** |
| | Gate moving (OUT 6 on), hall displays | **Y** |
| | Chief button on (OUT 7 on) | **X** |
| **C, D** alarm | Alarm over (OUT 3 and OUT 4 off), system armed | **A** |
| | Alarm over (OUT 3 and OUT 4 off), system disarmed | **B** |
| | Alarm accepted (OUT 3 off, OUT 4 on) | **E** |
| **E** accepted alarm | Alarm over (OUT 4 off), system armed | **A** |
| | Alarm over (OUT 4 off), system disarmed | **B** |
| | Alarm (OUT 3 on) | **C, D** |
| **G** doorbell | Alarm system armed (OUT 2 on) | **A** |
| | Doorbell over (OUT 5 off) | **B** |
| | Alarm (OUT 3 on) | **C, D** |
| | Gate moving (OUT 6 on), hall displays | **Y** |
| **Y** gate moving | Alarm system armed (OUT 2 on) | **A** |
| | Gate stopped (OUT 6 off) | **B** |
| | Alarm (OUT 3 on) | **C, D** |
| | Gate stopped (OUT 6 off), doorbell still ringing | **G** |
| **X** chief button | Button off (OUT 7 off) | **B** |
| | Alarm system armed (OUT 2 on) | **A** |
| | Alarm (OUT 3 on) | **C, D** |
| | Doorbell (OUT 5 on) | **G** |
| | Gate moving (OUT 6 on), hall displays | **Y** |

Wherever the table leads to **B**, it is **X** if OUT 7 is on.

### To verify on site

1. OUT 3 comes on only after the alarm tone, so pages C and D appear 7–10 s late.
   Either that is acceptable, or the SAA switches OUT 3 on at the TME alarm.
