### Detection (verdict “worth a look” or stronger)

| Kind | Method | 0.05 | 0.1 | 0.2 | 0.4 |
|---|---|---|---|---|---|
| JPEG | f5 | 0% of 24 | 0% of 24 | 0% of 24 | 0% of 24 |
| JPEG | jsteg | 79% of 24 | 96% of 24 | 100% of 24 | 100% of 24 |
| JPEG | juniward | 0% of 24 | 0% of 24 | 0% of 24 | 0% of 24 |
| JPEG | nsf5 | 0% of 24 | 0% of 24 | 0% of 24 | 0% of 24 |
| JPEG | uerd | 0% of 24 | 0% of 24 | 0% of 24 | 0% of 24 |
| PNG | lsb_rand | 100% of 24 | 100% of 24 | 100% of 24 | 100% of 24 |
| PNG | lsb_seq | 96% of 24 | 100% of 24 | 100% of 24 | 100% of 24 |
| PNG | lsbm | 0% of 24 | 4% of 24 | 4% of 24 | 0% of 24 |

| Kind | Hidden by | Found |
|---|---|---|
| container | appended | 1 of 1 |
| container | attachment | 1 of 1 |
| container | audio_lsb | 1 of 1 |
| container | audio_message | 1 of 1 |
| container | chunk | 1 of 1 |
| container | metadata | 4 of 4 |
| container | polyglot | 1 of 1 |
| container | unreferenced | 1 of 1 |
| png | message_len32 | 2 of 2 |
| png | message_plaintext | 2 of 2 |
| png | message_stegano | 2 of 2 |
| png | message_zip_bgr | 2 of 2 |

### False alarms on clean files

| Clean files | Count | Flagged | Any notice |
|---|---|---|---|
| container | 4 | 0 (0%) | 0 |
| jpeg | 76 | 0 (0%) | 0 |
| png | 76 | 0 (0%) | 0 |
| re-saved JPEGs | 48 | 0 (0%) | 0 |
| rewritten JPEGs | 76 | 0 (0%) | 0 |
| screenshots and graphics | 57 | 0 (0%) | 0 |

### Payload estimates (LSB replacement at random places)

| Payload | RS | SPA | WS |
|---|---|---|---|
| 0.05 | 0.064 ± 0.023 | 0.059 ± 0.015 | 0.060 ± 0.011 |
| 0.1 | 0.113 ± 0.014 | 0.108 ± 0.016 | 0.125 ± 0.022 |
| 0.2 | 0.220 ± 0.018 | 0.214 ± 0.021 | 0.244 ± 0.042 |
| 0.4 | 0.416 ± 0.015 | 0.406 ± 0.014 | 0.468 ± 0.046 |

### Statistics on clean files (max and 99th percentile)

| Statistic | Files | Median | 99th pct | Max |
|---|---|---|---|---|
| min(RS, SPA, WS) | 133 | 0.0005 | 0.0112 | 0.0124 |
| WS | 133 | 0.0008 | 0.0124 | 0.0159 |
| chi-square (sequential) | 133 | 0.0000 | 1.0000 | 1.0000 |
| WS on the chi-square prefix | 21 | 0.0158 | 0.1145 | 0.1145 |
| JSteg rate | 176 | 0.0065 | 0.1672 | 0.1672 |
| JSteg chi-square | 200 | 0.0000 | 0.0000 | 0.0000 |
| F5 β | 200 | 0.0012 | 1.0000 | 1.0000 |
| calibration distance | 200 | 0.0124 | 0.4557 | 0.4573 |

1124 files, 787 with hidden data; median 19 ms per file, slowest 164 ms.
