# 04 – Software Architecture

<sub>© 2026 Outthinkx by Luca De Simoni. All rights reserved. Proprietary, not open source. See [LICENSE](../LICENSE).</sub>

## Stack

| Layer | Choice | Why |
|---|---|---|
| OS image | Yocto (meta-raspberrypi + meta-rauc) or Buildroot, minimal | Reproducible builds, small attack surface, known package list for the SCI |
| Root filesystem | read-only ext4/squashfs + dm-verity, A/B slots | Power-cut safe, tamper evident, enables rollback |
| Data partition | `/data`, ext4, `commit=60`, `noatime` | Queue snapshots and logs only; limits flash wear |
| Updates | RAUC with signed bundles, boot counter | Atomic A/B install, automatic fallback |
| Supervision | systemd, `WatchdogSec`, external HW watchdog | Restart on hang, reset on deadlock |
| Application | Rust, `#![forbid(unsafe_code)]`, no async runtime | Memory safety, deterministic 1 Hz loop, ~600 KB binary |
| I/O adapters | `cfb-io` (separate service): gpsd, libgpiod, ModemManager, iwd, Certus AT driver | Keeps drivers out of the decision logic; writes one input line/s |
| Ground link security | One WireGuard tunnel per bearer to the operator ground service | Outbound only, small, fast handshake over satcom; policy routing by source address pins each tunnel to its bearer |
| Air-ground protocol | CFB frames in UDP, acked by sequence number (`cfb-drivers/link_udp.rs`, reference ground: `cfb-ground`) | End-to-end delivery, no TCP head-of-line blocking on lossy satcom |
| Edge apps | Declarative signed rule packages (`cfb-core::edge`), see `06-edge-apps.md` | Results instead of raw data on paid links |

## Modules in software

Each hardware module maps to one `cfb-core` component, created only if the
module is in `[modules]`:

| Hardware module | Component | Output |
|---|---|---|
| ARINC 429 RX | `arinc429::Decoder` (configurable label table) | named parameters with SSM + age |
| Reference sensor: GNSS | `gnss::NmeaParser` | own fix, time |
| Reference sensor: IMU | `imu::ImuProcessor`, `imu::EngineVibDetector` | vibration, long. accel, Nz; engine running |
| (all of the above) | `reference::select` | one `Reference`: position, GS, track, altitude, VS, engine, with source and cross-check flags |
| Wi-Fi / Cellular 4G·5G / Satcom | `link::LinkManager` | permitted + chosen bearer |

## Process view

```
 cfb-io  ──(FIFO /run/cfb/inputs, 1 line/s)──▶  cfbd  ──▶ link adapters (per bearer)
   │                                              │
   ├ ARINC 429 RX (SPI): raw words                ├ ARINC decoder, NMEA parser, IMU processor
   ├ own GNSS (UART): raw NMEA                    ├ reference selection + cross-check
   ├ own IMU (SPI/IIO): raw samples, 100 Hz       ├ phase detector
   ├ gpiod (WoW, oil press, maint key, PWR_FAIL)  ├ link policy + RF enables
   ├ ModemManager / iwd / Certus status           ├ reports + IMU advisories → queue
   └ module ID EEPROMs (at boot)                  └ update gate (maintenance page)
```

`cfb-io` only moves raw data; all decoding is in `cfb-core`, so it is
covered by the HLR tests. `cfbd` never touches hardware directly. Everything it decides is in
`cfb-core`, which has no I/O apart from the queue snapshot. That is what makes
the HLR tests meaningful: the tests exercise the same code that flies.

## High-level requirements (HLR)

| ID | Requirement | Implemented | Verified by |
|---|---|---|---|
| CFB-HLR-010 | Unknown phase shall be treated as airborne | `phase.rs` `is_confirmed_ground` | `starts_unknown_without_inputs`, link tests |
| CFB-HLR-011 | WoW shall be the primary phase source | `phase.rs` `indicate` | `wow_ground_needs_confirm_time` |
| CFB-HLR-012 | WoW=ground with GS > airborne threshold shall give Unknown immediately | `phase.rs` | `wow_disagreeing_with_gnss_goes_unknown_immediately` |
| CFB-HLR-013 | Without WoW, GS with hysteresis band shall decide | `phase.rs` | `takeoff_and_landing_with_gnss_only`, `short_gust_does_not_flip_phase` |
| CFB-HLR-014 | Input loss > timeout shall give Unknown | `phase.rs` | `input_loss_times_out_to_unknown` |
| CFB-HLR-016 | With `baro_cue`, the own barometer shall only make the phase more restrictive: high above the learned ground altitude while GNSS says slow → Unknown; no GNSS but high → Airborne; never OnGround from the barometer | `phase.rs` | `baro_cue_off_has_no_effect`, `frozen_gnss_with_climbing_baro_goes_unknown`, `gnss_lost_at_altitude_baro_says_airborne`, `baro_never_declares_ground` |
| CFB-HLR-020 | Ground-only links shall transmit only with ground confirmed | `link.rs` `tx_permitted` | `cellular_and_wifi_never_transmit_unless_ground_confirmed` |
| CFB-HLR-021 | Links shall carry only priorities ≥ their minimum | `link.rs` `select` | `airborne_uses_satcom_for_critical_only` |
| CFB-HLR-022 | Metered links shall respect a per-flight byte budget | `link.rs` | `flight_budget_caps_satcom` |
| CFB-HLR-023 | Cheapest permitted link shall be chosen | `link.rs` | `ground_prefers_cheapest`, `leo_preferred_over_iridium_in_flight_when_enabled` |
| CFB-HLR-024 | Each radio shall be switched off by its configured command whenever transmission is not permitted, and "off" re-asserted periodically | `cfbd` RF control, `config.rs` `RfCommands` | `bench_config_parses_with_rf_and_transport`; bench tests T6, T11–T13 |
| CFB-HLR-025 | Links behind a physical radio switch shall be inhibited while the switch is OFF or its state is unknown | `cfbd` (switch handling), `config.rs` `RfSwitchConfig` | portable end-to-end run (docs/10 T19) |
| CFB-HLR-026 | On power-fail the queue shall be saved at once; after `shutdown_after_s` a final snapshot and clean power-off | `cfbd` (power fail) | portable end-to-end run (docs/10 T20) |
| CFB-HLR-030 | Queue shall be byte-bounded; evict lowest priority oldest first, never higher priority | `queue.rs` `push` | `eviction_lowest_priority_oldest_first`, `low_priority_never_evicts_higher` |
| CFB-HLR-031 | Expired messages shall be dropped | `queue.rs` `expire` | `ttl_expiry` |
| CFB-HLR-032 | Corrupt/missing snapshot shall give empty queue, not a failure | `queue.rs` `load_or_new` | `save_and_load_file`, `snapshot_roundtrip_and_corruption` |
| CFB-HLR-033 | A sent message shall stay queued until acked by the ground, and be resent after `retry_s` | `queue.rs` `peek_ready`/`mark_sent` | `sent_messages_wait_for_ack_then_retry` |
| CFB-HLR-040 | Update only parked, engine off, maint mode, voltage OK, signed, in ASCI, hash OK | `update.rs` | all `update::tests` |
| CFB-HLR-041 | OTA download only over a link permitted for downloads (in flight: configured unmetered links only) | `ota.rs`, `cfbd`, `config.rs` | `happy_path`, `inflight_download_over_cellular_rejected` |
| CFB-HLR-042 | OTA install only with gate open and technician confirmation | `ota.rs` | `happy_path` |
| CFB-HLR-043 | Reboot into the new slot deferred until the gate is open again | `ota.rs` | `reboot_deferred_until_gate_open_again` |
| CFB-HLR-044 | Interrupted download resumes; failed verification discards the package | `ota.rs`, `ota_exec.rs` | `link_loss_aborts_and_resumes`, `bad_package_not_retried_until_new_announcement`, `verify_dir_accepts_signed_package_and_rejects_tampered_bundle` |
| CFB-HLR-050 | Config allowing cellular/Wi-Fi client in flight shall be rejected | `config.rs` `validate` | `cellular_in_flight_is_rejected` |
| CFB-HLR-055 | ARINC 429 words with bad parity, non-normal SSM, wrong channel/SDI or stale age shall not be used | `arinc429.rs` `Decoder` | `decoder_filters_parity_ssm_and_age`, `channel_and_sdi_filters` |
| CFB-HLR-056 | BNR/BCD decoding per ARINC 429 (sign bit 29, up to 20 significant bits) | `arinc429.rs` | `bnr_roundtrip_positive_and_negative`, `known_bnr_vector`, `bcd_decoding` |
| CFB-HLR-057 | NMEA sentences with bad checksum or void fix shall not be used | `gnss.rs` | `rejects_bad_checksum_and_void_fix`, `stale_fix_not_returned` |
| CFB-HLR-058 | IMU samples shall be rotated to aircraft axes per installed mounting | `imu.rs` `Mounting` | `mounting_parse_and_apply` |
| CFB-HLR-059 | Engine running from vibration with on/off delays; no IMU data = unknown | `imu.rs` `EngineVibDetector` | `engine_detection_with_delays` |
| CFB-HLR-060 | Each quantity from the best valid source (aircraft > own sensor; discrete > IMU) | `reference.rs` `select` | `aircraft_source_preferred_when_valid`, `falls_back_to_own_gnss_when_arinc_stale_or_absent`, `engine_discrete_overrides_vibration` |
| CFB-HLR-061 | Aircraft vs own GNSS disagreement shall be flagged and reported | `reference.rs`, `cfbd` | `disagreement_flagged` |
| CFB-HLR-062 | Own barometer altitude used when no aircraft altitude; aircraft altitude always preferred | `reference.rs` `apply_baro` | `baro_altitude_and_priority` |
| CFB-HLR-070 | Configured vs detected modules shall be compared and mismatches reported | `modules.rs` | `detection_mismatch_reported` |
| CFB-HLR-071 | A link or input shall only be enabled if its module is fitted | `config.rs` `validate_modules` | `enabled_link_without_module_rejected` |
| CFB-HLR-072 | Module ID EEPROM records shall be used only with valid magic, version, length and CRC-16 and all required fields; blank, foreign or corrupt EEPROMs shall be reported and not count as detected modules | `module_id.rs` `ModuleId::decode`, `cfb-drivers/module_eeprom.rs` | `module_record_roundtrip_in_a_blank_eeprom`, `module_record_errors_are_reported_not_panics`, `crc16_check_value`, `scan_reads_records_and_reports_foreign_eeproms` |
| CFB-HLR-080 | Edge apps shall only read a data copy and return outputs; no other access | `edge.rs` `EdgeApp`, `DataView` | by construction (interface), reviewed |
| CFB-HLR-081 | Edge outputs limited per tick, per size and per flight | `edge.rs` `EdgeRuntime` | `runtime_rate_limits_and_budget` |
| CFB-HLR-082 | A panicking or CPU-overrunning app shall be disabled without affecting others | `edge.rs` | `panicking_app_is_disabled_others_continue`, `cpu_overrun_disables_after_limit` |
| CFB-HLR-083 | App packages shall be signed and listed in the ASCI | `edge.rs` `load_verified` | `signed_package_must_be_in_asci` |
| CFB-HLR-084 | Exceedance, trend and summary rules per package definition | `edge.rs` `RuleApp` | `exceedance_start_and_end`, `short_exceedance_not_reported`, `trend_needs_stability_and_reports_once_per_flight`, `summary_at_engine_stop` |
| CFB-HLR-085 | Edge outputs beyond the per-tick rate shall wait in a bounded per-app backlog and be sent in order on following ticks; only outputs beyond the backlog limit or the flight budget are dropped, and drops are reported aggregated per reason | `edge.rs` `EdgeRuntime::tick` | `burst_is_delivered_completely_over_following_ticks`, `backlog_overflow_drops_only_the_excess`, `runtime_rate_limits_and_budget`, `limits_from_older_config_without_new_field` |
| CFB-HLR-086 | Before installation, every parameter an edge app package reads shall be shown to be provided by the box, a fitted sensor module or the installation's ARINC 429 label table (`cfbd --check`); each aircraft type profile shall pass this check with its app packages | `edge.rs` `AppPackage::missing_params`, `config.rs` `Config::edge_params`, `cfbd --check` | `every_type_profile_supports_its_edge_apps`, `pilatus_launch_types_share_one_pc12_app_and_split_pc24_engines`, `missing_parameters_are_reported` |
| CFB-HLR-090 | Only frames from the configured ground address shall be accepted; link up/down from ground replies (strict) or unanswered sends (metered) | `cfb-drivers/link_udp.rs` | `send_ack_and_uplink_roundtrip`, `foreign_sender_ignored`, `metered_bearer_optimistic_until_unanswered` |
| CFB-HLR-091 | Iridium SBD: frames batched into ≤ 340-byte MO messages; acked only on gateway success (MO status 0–4); duplicates suppressed; weak signal holds frames | `sbd.rs`, `cfb-drivers/link_sbd.rs` | `pack_respects_limit_and_roundtrips`, `parse_modem_responses`, `link_batches_frames_and_acks_after_gateway_ok`, `no_ack_without_gateway_success_and_link_goes_down`, `weak_signal_holds_frames`, `oversize_frame_refused_up_front` |
| CFB-HLR-092 | Iridium MT (uplink) messages shall be read when a session reports one, decoded as CFB frames and delivered as uplink; follow-up sessions while more are queued, without resending MO data | `cfb-drivers/link_sbd.rs` | `modem_reads_mt_after_session`, `mt_messages_arrive_as_uplink_and_queue_is_drained` |
| CFB-HLR-093 | Files from the outbox shall be sent only over ground links as chunk frames that each fit one tunnel packet; the ground shall accept a file only when all chunks are present and its SHA-256 matches, ignore duplicate chunks and re-sent files, and report a corrupt file; queueing shall precede moving the file so a crash can duplicate but never lose it | `filexfer.rs`, `cfbd` `queue_outbox`, `cfb-ground/store.rs` | `file_split_parse_assemble_roundtrip`, `file_corruption_and_bad_names_rejected`, `files_reassembled_in_any_order_once_and_verified`, `files_written_to_directory_and_retention_purges` |
| CFB-HLR-100 | Status lights: green = radios allowed (blink: no link yet), amber = radios forced off (blink: phase unknown), red = fault; green and amber never together | `status.rs`, `cfb-drivers/led.rs` | `green_and_amber_never_both_on`, `typical_states`, `writes_only_on_change` |
| CFB-HLR-110 | Every parser of external data (frames, SBD, NMEA, ARINC, queue snapshot, config, app packages, CSV logs, input lines) shall reject malformed input without panicking or unbounded memory use | all parsers; `cfbd/input.rs` | `tests/robustness.rs` (6 suites × 20 000 inputs), `long_lines_and_bad_utf8_do_not_stop_input` |
| CFB-HLR-111 | Input lines: bulk tokens last (IMU, then ARINC); an over-long line is cut so only bulk tail data is lost; ARINC words must be exactly 8 hex digits; cuts are counted and reported (status, health at most once a minute) | `cfbd/input.rs`, `cfb-io`, `cfbd` | `truncated_line_keeps_early_tokens_and_drops_partial_words`, `long_lines_and_bad_utf8_do_not_stop_input`; load test docs/17 |
| CFB-HLR-112 | The ARINC 429 receiver configuration shall be read back after start; on a mismatch or any receiver I/O error ARINC input shall stop (aircraft data then times out and own sensors take over); each poll shall read at most one FIFO depth per receiver and count full-FIFO events | `cfb-drivers/a429_hi3593.rs`, `cfb-io` | `hi3593_init_sets_speed_and_passes_self_test`, `hi3593_missing_chip_fails_self_test`, `hi3593_poll_drains_both_receivers_in_order_with_channel_numbers`, `hi3593_poll_is_bounded_and_counts_full_fifo` |
| CFB-HLR-120 | Maintenance page as a separate process: reads the status snapshot; only two actions (maintenance mode, install confirm), each token-protected (constant-time compare, delay on failure); all output escaped; no access to radios, links or update gate | `cfbd/status_out.rs`, `cfb-maint` | `writes_valid_json_atomically`, `escaping_and_token_compare`, `status_page_renders_and_escapes`, `actions_need_token_and_only_touch_their_file`, `real_http_roundtrip` |
| CFB-HLR-130 | Ground web view: with users configured, access only with a valid account (PBKDF2-HMAC-SHA256, salted) or the view token; file downloads only for the admin role; failed logins slowed | `cfb-ground/auth.rs`, `web.rs` | `pbkdf2_hmac_sha256_known_vectors`, `users_login_roles_and_bad_input`, `user_roles_control_downloads`, `view_token_enforced_and_kept_on_links` |
| CFB-HLR-131 | Ground retention: frames, positions and files older than the configured days shall be deleted, unfinished files after 30 days | `cfb-ground/store.rs` `purge` | `files_written_to_directory_and_retention_purges` |
| CFB-HLR-132 | Ground alerts: events matching the alert patterns shall start the configured program without a shell, each (box, text) at most once per 10 min and at most 30 alerts per minute, suppressed alerts counted | `cfb-ground/alert.rs` | `alert_patterns_match_event_texts`, `alerts_deduplicated_and_rate_limited` |
| CFB-HLR-133 | Integrated unit: the `cell_enable` line into the RF interlock shall be driven low at start and high only while the cellular link is fitted and permitted; a failing output shall be reported once as a health event | `cfb-drivers/hw_out.rs`, `cfbd` | `cell_enable_starts_low_follows_permission_and_reports_failure_once` |
| CFB-HLR-134 | Integrated unit: the external watchdog input shall change level once per main-loop pass, at the same point as the systemd watchdog notification, so a hung `cfbd` causes a hardware reset | `cfb-drivers/hw_out.rs`, `cfbd` | `watchdog_kick_toggles_every_call` |
| CFB-HLR-135 | HI-35990 octal receiver: every channel's control register shall be written and read back at start, unused channels held in reset, each used channel shall pass a loopback test (test word received bit-exact) before data is accepted, configured labels (≤ 16 per channel) loaded into the chip's filter and read back; any failure stops ARINC input; each poll reads at most one FIFO depth per channel and counts full-FIFO events | `cfb-drivers/a429_hi35990.rs`, `cfb-io` | `hi35990_init_passes_loopback_and_holds_unused_channels_in_reset`, `hi35990_missing_chip_or_wrong_bit_order_fails_init`, `hi35990_poll_filters_labels_and_numbers_channels`, `hi35990_full_fifo_counted_and_poll_bounded`, `label_filter_per_channel_and_limit` |
| CFB-HLR-136 | Integrated unit: the supercapacitor controller shall be configured at start (measurement period, scale; read back) and read once a minute; capacitance below the configured share of nominal, ESR above the limit, a cell-count mismatch, a failed measurement with input power present, or an unreadable controller shall each be reported once as a health event, and recovery reported | `cfb-core/supercap.rs`, `cfb-drivers/ltc3350.rs`, `cfbd` | `ltc3350_scaling_follows_data_sheet`, `supercap_assessment_reports_weak_bank_only_with_power`, `supercap_config_limits`, `ltc3350_init_schedules_test_and_reads_registers` |

## Phase logic

```
             WoW=air or GS ≥ 50 kt for 5 s
  ┌────────┐ ───────────────────────────────▶ ┌──────────┐
  │OnGround│                                  │ Airborne │
  └────────┘ ◀─────────────────────────────── └──────────┘
      ▲      WoW=ground or GS ≤ 35 kt for 20 s     │
      │                                            │
      │   ground confirmed     inputs lost / WoW=ground but fast
      │                            (immediate)     ▼
      └──────────────────────────────────── ┌─────────┐
                                            │ Unknown │  = treated as airborne
                                            └─────────┘
```

Ground speed comes from the reference selection, so the phase logic keeps
working through a loss of the ARINC source (it falls back to own GNSS).

Takeoff and landing rolls (WoW on, speed high) show up as `Unknown`. That is
on purpose: ground-only radios are already off during the roll.

## Data efficiency (in flight)

| Item | JSON over HTTPS | CFB frame |
|---|---|---|
| Position report | ~150 B payload + TLS/HTTP overhead (~1 KB+) | **30 B** incl. header and CRC |
| Per hour at 1/min | ~60 KB+ | **1.8 KB** |
| Iridium budget default | – | 64 KiB/flight, ≈ 2000 reports |

Further savings available without format changes: batch several reports in
one satcom session; delta-encode positions in a batch.

## Resource targets

| | Target | Measured (x86_64 dev build) |
|---|---|---|
| `cfbd` binary | < 1 MB | 0.6 MB release, stripped |
| `cfbd` RSS | < 16 MB | to measure on target |
| CPU | < 5 % of one core | to measure on target |
| Flash writes | ≤ 1 snapshot/min | by design |
