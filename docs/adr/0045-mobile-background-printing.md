# ADR-0045: Print jobs in the background on the phone

- Status: proposed
- Date: 2026-12-12

## Context
The engine prints on its own threads and the shells only follow the job (ADR-0019, ADR-0031).
Neither shell told the system that a job was running. When the phone locked itself or the app
left the screen, the system stopped the process, the writes to the printer stopped and the
printer timed out in the middle of a batch (#74). The stall is platform behaviour read from the
documentation; it was not reproduced on a device.

## Decision
- **What counts as printing.** A job in state `printing`, or a `queued` one while the queue is
  not paused. A paused queue starts no job, so its waiting jobs hold nothing awake. Both shells
  compute it from the queue they already show (`PrintActivity.of`, `PrintJob.active`).
- **The screen stays on while a job prints**, on both platforms (`keepScreenOn`,
  `isIdleTimerDisabled`), so the phone does not lock itself during a batch.
- **Android: a `connectedDevice` foreground service** (`PrintService`) with a partial wake
  lock, started when a job begins and stopped by itself when nothing prints. Its notification
  shows the progress and opens the app. New permissions: `FOREGROUND_SERVICE`,
  `FOREGROUND_SERVICE_CONNECTED_DEVICE` and `WAKE_LOCK`, granted at install, and
  `POST_NOTIFICATIONS`.
  - From Android 14 the system allows this service type only with a granted Bluetooth
    permission or one of a few install-time ones. Update (#288): the manifest declares
    `CHANGE_NETWORK_STATE` for it, so a job on a `tcp:` printer runs in the service without any
    Bluetooth permission; from Android 17 it needs the local-network permission, as the
    connection does. Any other job still needs the Bluetooth permission; without it (the
    simulator) the service is not started and the screen staying on is the only guard.
  - Android 12+ refuses to start it from the background, so a job an assistant queues through
    AppFunctions while the app is not on screen prints without it, as before.
  - Android 13+ shows the notification only with `POST_NOTIFICATIONS`, which the app asks for
    when a job starts. The job does not wait for the answer; refused, the service still runs
    and the job is listed in the system's active-apps panel only.
- **iOS: the `bluetooth-central` background mode** (`UIBackgroundModes` in `Info.plist`). iOS
  wakes the app for every answer of the printer, and the protocols answer each packet or page,
  so the engine keeps running. A background task (`beginBackgroundTask`, about 30 s) covers the
  time until the first answer. A network printer has no such mode: only the screen staying on
  and the background task protect its jobs.
- **Back on screen** both shells read the queue and the history again and, when nothing
  prints, the printer's status (`foregrounded()`), so a job that failed or a link that dropped
  while the app was held shows as such.
- **No engine change**, no new command and no new dependency (ADR-0042).

## Consequences
- Store review. Play asks for a foreground-service declaration for `connectedDevice` in the
  Play Console (a description and a short video of a print that continues in the background).
  App Review checks that `bluetooth-central` is used for a Bluetooth accessory, which it is. No
  data is collected, so the data safety form and the privacy details do not change.
- A long batch keeps the screen on and drains the battery faster for as long as it prints.
- Tests: `PrintServiceTest` on Android (Robolectric and the simulator), a `FeatureTests` case
  in LabelyKit. Whether a batch really survives a locked phone, on both platforms, is an open
  hand check with a printer.
