# Sound parameters

A sound carries two parameter tables: the element parameters (`PARAMS`) and the part
parameters (`PARTS`, both in `crates/sample-voice/src/params.rs`). Each row's index is the entry's position in its table (0-based,
the enum value); indices are positional and only ever grow at the end, so a sound saved before a
parameter existed still loads unchanged. `docs/sound-format.md` describes the blob and text form;
`docs/coverage.md` says what the engine plays of each parameter. This file is held to the code by the
`sound_parameters_doc` test in `crates/sample-voice/tests/core/docs.rs`: the index, id, range and default of every
row must match the `.inc` tables; the meaning column is not checked.

## Element parameters

| index | id | range | default | meaning |
|---|---|---|---|---|
| 0 | `ampeg_initial_level` | 0..127 | 0 | amplitude envelope |
| 1 | `ampeg_attack` | 0..127 | 0 | amplitude envelope |
| 2 | `ampeg_attack_level` | 0..127 | 127 | amplitude envelope |
| 3 | `ampeg_decay1` | 0..127 | 64 | amplitude envelope |
| 4 | `ampeg_decay1_level` | 0..127 | 127 | amplitude envelope |
| 5 | `ampeg_decay2` | 0..127 | 64 | amplitude envelope |
| 6 | `ampeg_decay2_level` | 0..127 | 127 | amplitude envelope |
| 7 | `ampeg_release` | 0..127 | 50 | amplitude envelope |
| 8 | `ampeg_veltime_segments` | 0..4 | 4 | amplitude envelope |
| 9 | `ampeg_veltime` | -64..63 | 0 | amplitude envelope |
| 10 | `ampeg_keytime` | -64..63 | 0 | amplitude envelope |
| 11 | `ampeg_keytime_center` | 0..127 | 24 | amplitude envelope |
| 12 | `ampeg_keytime_release` | 0..127 | 64 | amplitude envelope |
| 13 | `amp_velsens` | -64..63 | 0 | Level Velocity Sensitivity |
| 14 | `amp_veloffset` | 0..127 | 0 | Level Velocity Sensitivity |
| 15 | `amp_velcurve` | 0..4 | 3 | Level Velocity Sensitivity |
| 16 | `amp_level` | 0..127 | 127 | Element Level |
| 17 | `amp_pan` | 0..127 | 64 | Element Pan |
| 18 | `amp_scaling_key1` | 0..127 | 36 | level: velocity response, element level and pan, level scaling by key |
| 19 | `amp_scaling_key2` | 0..127 | 48 | level: velocity response, element level and pan, level scaling by key |
| 20 | `amp_scaling_key3` | 0..127 | 60 | level: velocity response, element level and pan, level scaling by key |
| 21 | `amp_scaling_key4` | 0..127 | 72 | level: velocity response, element level and pan, level scaling by key |
| 22 | `amp_scaling_offset1` | -128..127 | 0 | level: velocity response, element level and pan, level scaling by key |
| 23 | `amp_scaling_offset2` | -128..127 | 0 | level: velocity response, element level and pan, level scaling by key |
| 24 | `amp_scaling_offset3` | -128..127 | 0 | level: velocity response, element level and pan, level scaling by key |
| 25 | `amp_scaling_offset4` | -128..127 | 0 | level: velocity response, element level and pan, level scaling by key |
| 26 | `amp_keyfollow` | -64..63 | 0 | Level Scaling Break Point 1 |
| 27 | `pitcheg_hold` | 0..127 | 0 | pitch envelope |
| 28 | `pitcheg_attack` | 0..127 | 40 | pitch envelope |
| 29 | `pitcheg_decay1` | 0..127 | 64 | pitch envelope |
| 30 | `pitcheg_decay2` | 0..127 | 64 | pitch envelope |
| 31 | `pitcheg_release` | 0..127 | 64 | pitch envelope |
| 32 | `pitcheg_hold_level` | 0..255 | 128 | pitch envelope |
| 33 | `pitcheg_attack_level` | 0..255 | 128 | pitch envelope |
| 34 | `pitcheg_decay1_level` | 0..255 | 128 | pitch envelope |
| 35 | `pitcheg_decay2_level` | 0..255 | 128 | pitch envelope |
| 36 | `pitcheg_release_level` | 0..255 | 128 | pitch envelope |
| 37 | `pitcheg_depth` | -64..63 | 20 | pitch envelope |
| 38 | `pitcheg_veltime_segments` | 0..4 | 4 | pitch envelope |
| 39 | `pitcheg_veltime` | -64..63 | 0 | pitch envelope |
| 40 | `pitcheg_keytime` | -64..63 | 0 | pitch envelope |
| 41 | `pitcheg_keytime_center` | 0..127 | 60 | pitch envelope |
| 42 | `pitcheg_veldepth` | -64..63 | 0 | pitch envelope |
| 43 | `pitcheg_veldepth_curve` | 0..4 | 2 | pitch envelope |
| 44 | `fil_type` | 0..24 | 18 | Filter Type (0..21 standard, 22 PKG peaking, 23 LPF2 12 dB smooth, 24 LPF3 12 dB ladder) |
| 45 | `fil_cutoff` | 0..1023 | 1023 | Filter Cutoff Frequency |
| 46 | `fil_resonance` | 0..127 | 0 | Filter Cutoff Frequency |
| 47 | `fil_hpf_cutoff` | 0..1023 | 0 | HPF Cutoff Frequency |
| 48 | `fil_keyfollow` | 0..127 | 74 | Filter Cutoff Frequency |
| 49 | `fil_gain` | 0..255 | 230 | Filter Cutoff Frequency |
| 50 | `fil_velsens` | -64..63 | 0 | Filter Cutoff Velocity Sensitivity |
| 51 | `fil_distance` | -128..127 | 0 | Distance |
| 52 | `fileg_hold` | 0..127 | 0 | filter envelope |
| 53 | `fileg_attack` | 0..127 | 0 | filter envelope |
| 54 | `fileg_decay1` | 0..127 | 64 | filter envelope |
| 55 | `fileg_decay2` | 0..127 | 64 | filter envelope |
| 56 | `fileg_release` | 0..127 | 80 | filter envelope |
| 57 | `fileg_hold_level` | 0..255 | 128 | filter envelope |
| 58 | `fileg_attack_level` | 0..255 | 255 | filter envelope |
| 59 | `fileg_decay1_level` | 0..255 | 255 | filter envelope |
| 60 | `fileg_decay2_level` | 0..255 | 255 | filter envelope |
| 61 | `fileg_release_level` | 0..255 | 128 | filter envelope |
| 62 | `fileg_depth` | -64..63 | 40 | filter envelope |
| 63 | `fileg_veltime_segments` | 0..4 | 4 | filter envelope |
| 64 | `fileg_veltime` | -64..63 | 0 | filter envelope |
| 65 | `fileg_keytime` | -64..63 | 0 | filter envelope |
| 66 | `fileg_keytime_center` | 0..127 | 24 | filter envelope |
| 67 | `fileg_veldepth` | -64..63 | 0 | filter envelope |
| 68 | `fileg_veldepth_curve` | 0..4 | 2 | filter envelope |
| 69 | `elfo_mode` | 0..1 | 0 | LFO Speed Range |
| 70 | `elfo_pitch_ratio` | -128..127 | 0 | Controller Set 1-16 Switch |
| 71 | `elfo_amp_ratio` | -128..127 | 0 | Controller Set 1-16 Switch |
| 72 | `elfo_wave` | 0..2 | 1 | LFO Wave |
| 73 | `elfo_speed` | 0..63 | 38 | LFO Speed |
| 74 | `elfo_delay` | 0..127 | 0 | LFO Delay Time |
| 75 | `elfo_fade` | 0..127 | 0 | LFO Fade In Time |
| 76 | `elfo_keyon_reset` | 0..1 | 1 | LFO Key On Reset |
| 77 | `elfo_pitch_depth` | 0..127 | 0 | LFO Pitch Modulation Depth |
| 78 | `elfo_amp_depth` | 0..127 | 0 | LFO Amplitude Modulation Depth |
| 79 | `elfo_filter_depth` | 0..127 | 0 | LFO Filter Modulation Depth |
| 80 | `xa_control` | 0..7 | 0 | Element trigger mode |
| 81 | `element_group` | 1..8 | 1 | Element Group Number |
| 82 | `keyon_delay` | 0..127 | 0 | Key On Delay Time Length |
| 83 | `keyon_delay_note` | 0..21 | 0 | Key On Delay Tempo Sync Switch |
| 84 | `half_damper` | 0..1 | 0 | Half Damper Switch |
| 85 | `half_damper_time` | 0..127 | 127 | Half Damper Time |
| 86 | `eq_type` | 0..5 | 0 | element EQ (raw), measured: with the filter Thru the EQ is bypassed; otherwise Boost6/12/18 are flat gains of +6.02/+12.04/+18.06 dB, P.EQ a peak and 2-band two shelves (laws::elementEq) |
| 87 | `eq_q` | 0..31 | 0 | element EQ (raw), measured: with the filter Thru the EQ is bypassed; otherwise Boost6/12/18 are flat gains of +6.02/+12.04/+18.06 dB, P.EQ a peak and 2-band two shelves (laws::elementEq) |
| 88 | `eq_freq1` | 0..511 | 54 | element EQ (raw), measured: with the filter Thru the EQ is bypassed; otherwise Boost6/12/18 are flat gains of +6.02/+12.04/+18.06 dB, P.EQ a peak and 2-band two shelves (laws::elementEq) |
| 89 | `eq_gain1` | 32..96 | 64 | -12..+12 dB in 0.375 dB steps |
| 90 | `eq_freq2` | 0..511 | 231 | element EQ (raw), measured: with the filter Thru the EQ is bypassed; otherwise Boost6/12/18 are flat gains of +6.02/+12.04/+18.06 dB, P.EQ a peak and 2-band two shelves (laws::elementEq) |
| 91 | `eq_gain2` | 32..96 | 64 | element EQ (raw), measured: with the filter Thru the EQ is bypassed; otherwise Boost6/12/18 are flat gains of +6.02/+12.04/+18.06 dB, P.EQ a peak and 2-band two shelves (laws::elementEq) |
| 92 | `element_connection` | 0..2 | 0 | Element Connection Switch |
| 93 | `element_number` | 1..128 | 1 | Element number (its place in the part, 1-8; up to 128 accepted for parts of more elements) |
| 94 | `box_sw1` | 0..1 | 1 | the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on) |
| 95 | `box_sw2` | 0..1 | 1 | the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on) |
| 96 | `box_sw3` | 0..1 | 1 | the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on) |
| 97 | `box_sw4` | 0..1 | 1 | the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on) |
| 98 | `box_sw5` | 0..1 | 1 | the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on) |
| 99 | `box_sw6` | 0..1 | 1 | the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on) |
| 100 | `box_sw7` | 0..1 | 1 | the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on) |
| 101 | `box_sw8` | 0..1 | 1 | the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on) |
| 102 | `box_sw9` | 0..1 | 1 | the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on) |
| 103 | `box_sw10` | 0..1 | 1 | the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on) |
| 104 | `box_sw11` | 0..1 | 1 | the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on) |
| 105 | `box_sw12` | 0..1 | 1 | the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on) |
| 106 | `box_sw13` | 0..1 | 1 | the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on) |
| 107 | `box_sw14` | 0..1 | 1 | the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on) |
| 108 | `box_sw15` | 0..1 | 1 | the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on) |
| 109 | `box_sw16` | 0..1 | 1 | the element's switch for each controller box 1-16 (a box reaches the element only where its switch is on) |
| 110 | `fil_hpf_keyfollow` | 0..127 | 64 | HPF Cutoff Key Follow Sensitivity |
| 111 | `pitch_keyfollow` | 0..127 | 96 | Pitch Key Follow Sensitivity |
| 112 | `pitch_keyfollow_center` | 0..127 | 60 | Pitch Key Follow Sensitivity |
| 113 | `fil_scaling_key1` | 0..127 | 36 | Filter Cutoff Scaling Break Point 1 |
| 114 | `fil_scaling_key2` | 0..127 | 48 | Filter Cutoff Scaling Break Point 2 |
| 115 | `fil_scaling_key3` | 0..127 | 60 | Filter Cutoff Scaling Break Point 3 |
| 116 | `fil_scaling_key4` | 0..127 | 72 | Filter Cutoff Scaling Break Point 4 |
| 117 | `fil_scaling_offset1` | -128..127 | 0 | Filter Cutoff Scaling Offset 1 |
| 118 | `fil_scaling_offset2` | -128..127 | 0 | Filter Cutoff Scaling Offset 2 |
| 119 | `fil_scaling_offset3` | -128..127 | 0 | Filter Cutoff Scaling Offset 3 |
| 120 | `fil_scaling_offset4` | -128..127 | 0 | Filter Cutoff Scaling Offset 4 |
| 121 | `plfo_phase_offset` | 0..5 | 0 | Part LFO Phase Offset |
| 122 | `plfo_ratio1` | 0..127 | 127 | Part LFO Destination 1-3 Depth Ratio |
| 123 | `plfo_ratio2` | 0..127 | 127 | Part LFO Destination 1-3 Depth Ratio |
| 124 | `plfo_ratio3` | 0..127 | 127 | Part LFO Destination 1-3 Depth Ratio |
| 125 | `plfo_box_sw1` | 0..1 | 1 | LFO Box 1-3 Switch |
| 126 | `plfo_box_sw2` | 0..1 | 1 | LFO Box 1-3 Switch |
| 127 | `plfo_box_sw3` | 0..1 | 1 | LFO Box 1-3 Switch |
| 128 | `fil_res_velsens` | -64..63 | 0 | Filter Resonance Velocity Sensitivity |
| 129 | `pitch_velsens` | -64..63 | 0 | Pitch Velocity Sensitivity |
| 130 | `pitch_random` | 0..127 | 0 | Random Pitch Depth |
| 131 | `waveform` | 0..73 | 0 | Waveform |
| 132 | `key_lo` | 0..127 | 0 | Note Limit Low |
| 133 | `key_hi` | 0..127 | 127 | Note Limit High |
| 134 | `vel_lo` | 1..127 | 1 | Velocity Limit Low |
| 135 | `vel_hi` | 1..127 | 127 | Velocity Limit High |
| 136 | `coarse` | -48..48 | 0 | Coarse Tune |
| 137 | `fine` | -64..63 | 0 | Fine Tune |
| 138 | `pan_random` | 0..127 | 0 | Random Pan Depth |
| 139 | `vel_xfade` | 0..127 | 0 | Velocity Cross Fade |
| 140 | `pan_alternate` | -64..63 | 0 | Alternate Pan Depth |
| 141 | `receive_note_off` | 0..1 | 0 | Receive Note Off |
| 142 | `alternate_group` | 0..127 | 0 | Alternate Group |
| 143 | `key_output` | 0..95 | 0 | Drum Key Output Select |
| 144 | `pan_scaling` | -64..63 | 0 | Scaling Pan Depth |
| 145 | `fine_keyfollow` | -64..63 | 0 | Fine Tune Key Follow Scaling Sensitivity |
| 146 | `key_assign` | 0..1 | 1 | Drum Key Assign Mode |
| 147 | `box_sw17` | 0..1 | 1 | Controller Set 17-32 Switch |
| 148 | `box_sw18` | 0..1 | 1 | Controller Set 17-32 Switch |
| 149 | `box_sw19` | 0..1 | 1 | Controller Set 17-32 Switch |
| 150 | `box_sw20` | 0..1 | 1 | Controller Set 17-32 Switch |
| 151 | `box_sw21` | 0..1 | 1 | Controller Set 17-32 Switch |
| 152 | `box_sw22` | 0..1 | 1 | Controller Set 17-32 Switch |
| 153 | `box_sw23` | 0..1 | 1 | Controller Set 17-32 Switch |
| 154 | `box_sw24` | 0..1 | 1 | Controller Set 17-32 Switch |
| 155 | `box_sw25` | 0..1 | 1 | Controller Set 17-32 Switch |
| 156 | `box_sw26` | 0..1 | 1 | Controller Set 17-32 Switch |
| 157 | `box_sw27` | 0..1 | 1 | Controller Set 17-32 Switch |
| 158 | `box_sw28` | 0..1 | 1 | Controller Set 17-32 Switch |
| 159 | `box_sw29` | 0..1 | 1 | Controller Set 17-32 Switch |
| 160 | `box_sw30` | 0..1 | 1 | Controller Set 17-32 Switch |
| 161 | `box_sw31` | 0..1 | 1 | Controller Set 17-32 Switch |
| 162 | `box_sw32` | 0..1 | 1 | Controller Set 17-32 Switch |
| 163 | `key_box_sw1` | 0..1 | 1 | Key Controller Set 1 Switch |
| 164 | `key_box_sw2` | 0..1 | 1 | Key Controller Set 2 Switch |
| 165 | `key_box_sw3` | 0..1 | 1 | Key Controller Set 3 Switch |
| 166 | `key_box_sw4` | 0..1 | 1 | Key Controller Set 4 Switch |
| 167 | `pan_random_shape` | 0..5 | 0 | Random Pan Shape (not a reference parameter: 0 the reference, 1 even, 2 centre, 3 edge, 4 bias left, 5 bias right) |
| 168 | `osc_type` | 0..7 | 0 | Element oscillator mode (0 PCM, 1 VA Saw, 2 VA Square/PWM, 3 VA Tri, 4 VA Sine, 5 SuperSAW, 6 Noise White, 7 Noise Pink) |
| 169 | `osc_pw` | 0..127 | 64 | VA Square/PWM pulse width |
| 170 | `osc_detune` | 0..127 | 32 | SuperSAW detune spread |
| 171 | `osc_mix` | 0..127 | 64 | SuperSAW side-saw mix level |
| 172 | `elfo2_wave` | 0..8 | 0 | Element LFO 2 wave (0 Sine, 1 Tri, 2 SawUp, 3 SawDown, 4 Square, 5 Trapezoid, 6 S&H, 7 Random, 8 Step16) |
| 173 | `elfo2_speed` | 0..127 | 38 | Element LFO 2 speed (or tempo-sync note index) |
| 174 | `elfo2_tempo_sync` | 0..1 | 0 | Element LFO 2 tempo sync |
| 175 | `elfo2_delay` | 0..127 | 0 | Element LFO 2 delay |
| 176 | `elfo2_fade` | 0..127 | 0 | Element LFO 2 fade-in |
| 177 | `elfo2_pitch_depth` | -64..63 | 0 | Element LFO 2 pitch depth |
| 178 | `elfo2_filter_depth` | -64..63 | 0 | Element LFO 2 filter cutoff depth |
| 179 | `elfo2_amp_depth` | -64..63 | 0 | Element LFO 2 amplitude depth |
| 180 | `elfo2_pan_depth` | -64..63 | 0 | Element LFO 2 pan depth |
| 181 | `estep_mode` | 0..1 | 0 | Per-element 16-step LFO enable |
| 182 | `estep_speed` | 0..127 | 38 | Per-element 16-step LFO speed |
| 183 | `estep_tempo_sync` | 0..1 | 0 | Per-element 16-step LFO tempo sync |
| 184 | `estep_slope` | 0..3 | 0 | Per-element 16-step LFO slope (0 hold, 1 rising, 2 falling, 3 all) |
| 185 | `estep_cycle` | 1..16 | 16 | Per-element 16-step LFO step count |
| 186 | `estep_pitch_depth` | -64..63 | 0 | Per-element 16-step LFO pitch depth |
| 187 | `estep_filter_depth` | -64..63 | 0 | Per-element 16-step LFO filter cutoff depth |
| 188 | `estep_amp_depth` | -64..63 | 0 | Per-element 16-step LFO amplitude depth |
| 189 | `estep_step1` | -64..63 | 0 | Per-element 16-step LFO step 1 |
| 190 | `estep_step2` | -64..63 | 0 | Per-element 16-step LFO step 2 |
| 191 | `estep_step3` | -64..63 | 0 | Per-element 16-step LFO step 3 |
| 192 | `estep_step4` | -64..63 | 0 | Per-element 16-step LFO step 4 |
| 193 | `estep_step5` | -64..63 | 0 | Per-element 16-step LFO step 5 |
| 194 | `estep_step6` | -64..63 | 0 | Per-element 16-step LFO step 6 |
| 195 | `estep_step7` | -64..63 | 0 | Per-element 16-step LFO step 7 |
| 196 | `estep_step8` | -64..63 | 0 | Per-element 16-step LFO step 8 |
| 197 | `estep_step9` | -64..63 | 0 | Per-element 16-step LFO step 9 |
| 198 | `estep_step10` | -64..63 | 0 | Per-element 16-step LFO step 10 |
| 199 | `estep_step11` | -64..63 | 0 | Per-element 16-step LFO step 11 |
| 200 | `estep_step12` | -64..63 | 0 | Per-element 16-step LFO step 12 |
| 201 | `estep_step13` | -64..63 | 0 | Per-element 16-step LFO step 13 |
| 202 | `estep_step14` | -64..63 | 0 | Per-element 16-step LFO step 14 |
| 203 | `estep_step15` | -64..63 | 0 | Per-element 16-step LFO step 15 |
| 204 | `estep_step16` | -64..63 | 0 | Per-element 16-step LFO step 16 |

## Part parameters

| index | id | range | default | meaning |
|---|---|---|---|---|
| 0 | `bend_up` | -48..24 | 2 | Pitch Bend Range Upper / Lower |
| 1 | `bend_down` | -48..24 | -2 | Pitch Bend Range Upper / Lower |
| 2 | `mono` | 0..1 | 0 | Mono/Poly Mode |
| 3 | `portamento` | 0..127 | 0 | Portamento Switch, Time, Mode, Time Mode |
| 4 | `vel_depth` | 0..127 | 64 | Velocity Sensitivity Depth / Offset |
| 5 | `vel_offset` | 0..127 | 64 | Velocity Sensitivity Depth / Offset |
| 6 | `split_outputs` | 0..1 | 0 | Element Connection Switch |
| 7 | `box1_src` | 0..127 | 1 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 8 | `box1_dst` | 0..413 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 9 | `box1_ratio` | -128..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 10 | `box1_pol` | 0..1 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 11 | `box1_bank` | 0..25 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 12 | `box1_curve` | 0..31 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 13 | `box1_p1` | 0..127 | 5 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 14 | `box1_p2` | 0..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 15 | `box2_src` | 0..127 | 1 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 16 | `box2_dst` | 0..413 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 17 | `box2_ratio` | -128..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 18 | `box2_pol` | 0..1 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 19 | `box2_bank` | 0..25 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 20 | `box2_curve` | 0..31 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 21 | `box2_p1` | 0..127 | 5 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 22 | `box2_p2` | 0..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 23 | `box3_src` | 0..127 | 1 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 24 | `box3_dst` | 0..413 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 25 | `box3_ratio` | -128..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 26 | `box3_pol` | 0..1 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 27 | `box3_bank` | 0..25 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 28 | `box3_curve` | 0..31 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 29 | `box3_p1` | 0..127 | 5 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 30 | `box3_p2` | 0..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 31 | `box4_src` | 0..127 | 1 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 32 | `box4_dst` | 0..413 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 33 | `box4_ratio` | -128..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 34 | `box4_pol` | 0..1 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 35 | `box4_bank` | 0..25 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 36 | `box4_curve` | 0..31 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 37 | `box4_p1` | 0..127 | 5 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 38 | `box4_p2` | 0..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 39 | `box5_src` | 0..127 | 1 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 40 | `box5_dst` | 0..413 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 41 | `box5_ratio` | -128..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 42 | `box5_pol` | 0..1 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 43 | `box5_bank` | 0..25 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 44 | `box5_curve` | 0..31 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 45 | `box5_p1` | 0..127 | 5 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 46 | `box5_p2` | 0..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 47 | `box6_src` | 0..127 | 1 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 48 | `box6_dst` | 0..413 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 49 | `box6_ratio` | -128..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 50 | `box6_pol` | 0..1 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 51 | `box6_bank` | 0..25 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 52 | `box6_curve` | 0..31 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 53 | `box6_p1` | 0..127 | 5 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 54 | `box6_p2` | 0..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 55 | `box7_src` | 0..127 | 1 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 56 | `box7_dst` | 0..413 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 57 | `box7_ratio` | -128..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 58 | `box7_pol` | 0..1 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 59 | `box7_bank` | 0..25 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 60 | `box7_curve` | 0..31 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 61 | `box7_p1` | 0..127 | 5 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 62 | `box7_p2` | 0..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 63 | `box8_src` | 0..127 | 1 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 64 | `box8_dst` | 0..413 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 65 | `box8_ratio` | -128..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 66 | `box8_pol` | 0..1 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 67 | `box8_bank` | 0..25 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 68 | `box8_curve` | 0..31 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 69 | `box8_p1` | 0..127 | 5 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 70 | `box8_p2` | 0..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 71 | `box9_src` | 0..127 | 1 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 72 | `box9_dst` | 0..413 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 73 | `box9_ratio` | -128..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 74 | `box9_pol` | 0..1 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 75 | `box9_bank` | 0..25 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 76 | `box9_curve` | 0..31 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 77 | `box9_p1` | 0..127 | 5 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 78 | `box9_p2` | 0..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 79 | `box10_src` | 0..127 | 1 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 80 | `box10_dst` | 0..413 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 81 | `box10_ratio` | -128..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 82 | `box10_pol` | 0..1 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 83 | `box10_bank` | 0..25 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 84 | `box10_curve` | 0..31 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 85 | `box10_p1` | 0..127 | 5 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 86 | `box10_p2` | 0..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 87 | `box11_src` | 0..127 | 1 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 88 | `box11_dst` | 0..413 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 89 | `box11_ratio` | -128..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 90 | `box11_pol` | 0..1 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 91 | `box11_bank` | 0..25 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 92 | `box11_curve` | 0..31 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 93 | `box11_p1` | 0..127 | 5 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 94 | `box11_p2` | 0..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 95 | `box12_src` | 0..127 | 1 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 96 | `box12_dst` | 0..413 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 97 | `box12_ratio` | -128..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 98 | `box12_pol` | 0..1 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 99 | `box12_bank` | 0..25 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 100 | `box12_curve` | 0..31 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 101 | `box12_p1` | 0..127 | 5 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 102 | `box12_p2` | 0..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 103 | `box13_src` | 0..127 | 1 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 104 | `box13_dst` | 0..413 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 105 | `box13_ratio` | -128..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 106 | `box13_pol` | 0..1 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 107 | `box13_bank` | 0..25 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 108 | `box13_curve` | 0..31 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 109 | `box13_p1` | 0..127 | 5 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 110 | `box13_p2` | 0..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 111 | `box14_src` | 0..127 | 1 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 112 | `box14_dst` | 0..413 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 113 | `box14_ratio` | -128..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 114 | `box14_pol` | 0..1 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 115 | `box14_bank` | 0..25 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 116 | `box14_curve` | 0..31 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 117 | `box14_p1` | 0..127 | 5 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 118 | `box14_p2` | 0..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 119 | `box15_src` | 0..127 | 1 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 120 | `box15_dst` | 0..413 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 121 | `box15_ratio` | -128..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 122 | `box15_pol` | 0..1 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 123 | `box15_bank` | 0..25 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 124 | `box15_curve` | 0..31 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 125 | `box15_p1` | 0..127 | 5 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 126 | `box15_p2` | 0..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 127 | `box16_src` | 0..127 | 1 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 128 | `box16_dst` | 0..413 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 129 | `box16_ratio` | -128..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 130 | `box16_pol` | 0..1 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 131 | `box16_bank` | 0..25 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 132 | `box16_curve` | 0..31 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 133 | `box16_p1` | 0..127 | 5 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 134 | `box16_p2` | 0..127 | 0 | controller boxes 1-16 (the reference's controller sets, raw): source, destination (0 none), ratio, polarity (0 unipolar, 1 bipolar), curve bank, type and parameters; what the core reproduces: docs/coverage.md |
| 135 | `knob1` | 0..1023 | 512 | Assignable knob values 1-8 |
| 136 | `knob2` | 0..1023 | 512 | Assignable knob values 1-8 |
| 137 | `knob3` | 0..1023 | 512 | Assignable knob values 1-8 |
| 138 | `knob4` | 0..1023 | 512 | Assignable knob values 1-8 |
| 139 | `knob5` | 0..1023 | 512 | Assignable knob values 1-8 |
| 140 | `knob6` | 0..1023 | 512 | Assignable knob values 1-8 |
| 141 | `knob7` | 0..1023 | 512 | Assignable knob values 1-8 |
| 142 | `knob8` | 0..1023 | 512 | Assignable knob values 1-8 |
| 143 | `plfo_wave` | 0..12 | 0 | Part LFO wave, speed, phase, key-on reset, user wave |
| 144 | `plfo_speed` | 0..63 | 32 | Part LFO wave, speed, phase, key-on reset, user wave |
| 145 | `plfo_phase` | 0..5 | 0 | Part LFO wave, speed, phase, key-on reset, user wave |
| 146 | `plfo_tempo_sync` | 0..1 | 0 | Part LFO tempo sync, tempo speed, random speed |
| 147 | `plfo_tempo_speed` | 0..24 | 11 | Part LFO tempo sync, tempo speed, random speed |
| 148 | `plfo_delay` | 0..127 | 0 | Part LFO delay, fade in, hold, fade out |
| 149 | `plfo_fade_in` | 0..127 | 0 | Part LFO delay, fade in, hold, fade out |
| 150 | `plfo_hold` | 0..127 | 127 | Part LFO delay, fade in, hold, fade out |
| 151 | `plfo_fade_out` | 0..127 | 64 | Part LFO delay, fade in, hold, fade out |
| 152 | `plfo_keyon_reset` | 0..2 | 2 | Part LFO wave, speed, phase, key-on reset, user wave |
| 153 | `plfo_dst1` | 0..127 | 2 | Part LFO destinations and depths 1-3 |
| 154 | `plfo_depth1` | 0..127 | 0 | Part LFO destinations and depths 1-3 |
| 155 | `plfo_dst2` | 0..127 | 4 | Part LFO destinations and depths 1-3 |
| 156 | `plfo_depth2` | 0..127 | 0 | Part LFO destinations and depths 1-3 |
| 157 | `plfo_dst3` | 0..127 | 4 | Part LFO destinations and depths 1-3 |
| 158 | `plfo_depth3` | 0..127 | 0 | Part LFO destinations and depths 1-3 |
| 159 | `plfo_user_cycle` | 0..6 | 6 | Part LFO wave, speed, phase, key-on reset, user wave |
| 160 | `plfo_user_slope` | 0..3 | 0 | Part LFO wave, speed, phase, key-on reset, user wave |
| 161 | `plfo_user_step1` | -64..63 | 0 | the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270 degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on, 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth |
| 162 | `plfo_user_step2` | -64..63 | 0 | the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270 degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on, 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth |
| 163 | `plfo_user_step3` | -64..63 | 0 | the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270 degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on, 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth |
| 164 | `plfo_user_step4` | -64..63 | 0 | the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270 degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on, 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth |
| 165 | `plfo_user_step5` | -64..63 | 0 | the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270 degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on, 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth |
| 166 | `plfo_user_step6` | -64..63 | 0 | the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270 degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on, 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth |
| 167 | `plfo_user_step7` | -64..63 | 0 | the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270 degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on, 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth |
| 168 | `plfo_user_step8` | -64..63 | 0 | the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270 degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on, 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth |
| 169 | `plfo_user_step9` | -64..63 | 0 | the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270 degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on, 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth |
| 170 | `plfo_user_step10` | -64..63 | 0 | the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270 degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on, 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth |
| 171 | `plfo_user_step11` | -64..63 | 0 | the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270 degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on, 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth |
| 172 | `plfo_user_step12` | -64..63 | 0 | the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270 degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on, 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth |
| 173 | `plfo_user_step13` | -64..63 | 0 | the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270 degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on, 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth |
| 174 | `plfo_user_step14` | -64..63 | 0 | the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270 degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on, 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth |
| 175 | `plfo_user_step15` | -64..63 | 0 | the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270 degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on, 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth |
| 176 | `plfo_user_step16` | -64..63 | 0 | the part LFO (raw, as the reference stores it): wave (0 triangle, 1 triangle+, 2 saw up, 3 saw down, 4-8 squares of duty 1/4, 1/3, 1/2, 2/3, 3/4, 9 trapezoid, 10 S/H 1, 11 S/H 2, 12 user), speed, start phase (0, 90, 120, 180, 240, 270 degrees), tempo sync and its note length, delay, fade in, hold (127: hold), fade out, key-on reset (0 off, 1 each on, 2 first on), three destination slots (the reference's LFO destination number) and depths, the user wave's cycle (2, 3, 4, 6, 8, 12, 16 steps), slope (off, up, down, up and down) and step values (as displayed), random speed depth |
| 177 | `plfo_random_speed` | 0..127 | 0 | Part LFO tempo sync, tempo speed, random speed |
| 178 | `part_cutoff` | -64..63 | 0 | Filter Cutoff, Resonance offsets |
| 179 | `part_resonance` | -64..63 | 0 | Filter Cutoff, Resonance offsets |
| 180 | `part_feg_depth` | -64..63 | 0 | FEG Depth offset |
| 181 | `key_assign` | 0..1 | 1 | Key Assign Mode |
| 182 | `portamento_mode` | 0..1 | 1 | Portamento Switch, Time, Mode, Time Mode |
| 183 | `portamento_time_mode` | 0..3 | 0 | Portamento Switch, Time, Mode, Time Mode |
| 184 | `drum_kit` | 0..1 | 0 | Drum Kit |
| 185 | `detune` | -128..127 | 0 | Part Detune |
| 186 | `box17_src` | 0..127 | 1 | Controller box 17 |
| 187 | `box17_dst` | 0..413 | 0 | Controller box 17 |
| 188 | `box17_ratio` | -128..127 | 0 | Controller box 17 |
| 189 | `box17_pol` | 0..1 | 0 | Controller box 17 |
| 190 | `box17_bank` | 0..25 | 0 | Controller box 17 |
| 191 | `box17_curve` | 0..31 | 0 | Controller box 17 |
| 192 | `box17_p1` | 0..127 | 5 | Controller box 17 |
| 193 | `box17_p2` | 0..127 | 0 | Controller box 17 |
| 194 | `box18_src` | 0..127 | 1 | Controller box 18 |
| 195 | `box18_dst` | 0..413 | 0 | Controller box 18 |
| 196 | `box18_ratio` | -128..127 | 0 | Controller box 18 |
| 197 | `box18_pol` | 0..1 | 0 | Controller box 18 |
| 198 | `box18_bank` | 0..25 | 0 | Controller box 18 |
| 199 | `box18_curve` | 0..31 | 0 | Controller box 18 |
| 200 | `box18_p1` | 0..127 | 5 | Controller box 18 |
| 201 | `box18_p2` | 0..127 | 0 | Controller box 18 |
| 202 | `box19_src` | 0..127 | 1 | Controller box 19 |
| 203 | `box19_dst` | 0..413 | 0 | Controller box 19 |
| 204 | `box19_ratio` | -128..127 | 0 | Controller box 19 |
| 205 | `box19_pol` | 0..1 | 0 | Controller box 19 |
| 206 | `box19_bank` | 0..25 | 0 | Controller box 19 |
| 207 | `box19_curve` | 0..31 | 0 | Controller box 19 |
| 208 | `box19_p1` | 0..127 | 5 | Controller box 19 |
| 209 | `box19_p2` | 0..127 | 0 | Controller box 19 |
| 210 | `box20_src` | 0..127 | 1 | Controller box 20 |
| 211 | `box20_dst` | 0..413 | 0 | Controller box 20 |
| 212 | `box20_ratio` | -128..127 | 0 | Controller box 20 |
| 213 | `box20_pol` | 0..1 | 0 | Controller box 20 |
| 214 | `box20_bank` | 0..25 | 0 | Controller box 20 |
| 215 | `box20_curve` | 0..31 | 0 | Controller box 20 |
| 216 | `box20_p1` | 0..127 | 5 | Controller box 20 |
| 217 | `box20_p2` | 0..127 | 0 | Controller box 20 |
| 218 | `box21_src` | 0..127 | 1 | Controller box 21 |
| 219 | `box21_dst` | 0..413 | 0 | Controller box 21 |
| 220 | `box21_ratio` | -128..127 | 0 | Controller box 21 |
| 221 | `box21_pol` | 0..1 | 0 | Controller box 21 |
| 222 | `box21_bank` | 0..25 | 0 | Controller box 21 |
| 223 | `box21_curve` | 0..31 | 0 | Controller box 21 |
| 224 | `box21_p1` | 0..127 | 5 | Controller box 21 |
| 225 | `box21_p2` | 0..127 | 0 | Controller box 21 |
| 226 | `box22_src` | 0..127 | 1 | Controller box 22 |
| 227 | `box22_dst` | 0..413 | 0 | Controller box 22 |
| 228 | `box22_ratio` | -128..127 | 0 | Controller box 22 |
| 229 | `box22_pol` | 0..1 | 0 | Controller box 22 |
| 230 | `box22_bank` | 0..25 | 0 | Controller box 22 |
| 231 | `box22_curve` | 0..31 | 0 | Controller box 22 |
| 232 | `box22_p1` | 0..127 | 5 | Controller box 22 |
| 233 | `box22_p2` | 0..127 | 0 | Controller box 22 |
| 234 | `box23_src` | 0..127 | 1 | Controller box 23 |
| 235 | `box23_dst` | 0..413 | 0 | Controller box 23 |
| 236 | `box23_ratio` | -128..127 | 0 | Controller box 23 |
| 237 | `box23_pol` | 0..1 | 0 | Controller box 23 |
| 238 | `box23_bank` | 0..25 | 0 | Controller box 23 |
| 239 | `box23_curve` | 0..31 | 0 | Controller box 23 |
| 240 | `box23_p1` | 0..127 | 5 | Controller box 23 |
| 241 | `box23_p2` | 0..127 | 0 | Controller box 23 |
| 242 | `box24_src` | 0..127 | 1 | Controller box 24 |
| 243 | `box24_dst` | 0..413 | 0 | Controller box 24 |
| 244 | `box24_ratio` | -128..127 | 0 | Controller box 24 |
| 245 | `box24_pol` | 0..1 | 0 | Controller box 24 |
| 246 | `box24_bank` | 0..25 | 0 | Controller box 24 |
| 247 | `box24_curve` | 0..31 | 0 | Controller box 24 |
| 248 | `box24_p1` | 0..127 | 5 | Controller box 24 |
| 249 | `box24_p2` | 0..127 | 0 | Controller box 24 |
| 250 | `box25_src` | 0..127 | 1 | Controller box 25 |
| 251 | `box25_dst` | 0..413 | 0 | Controller box 25 |
| 252 | `box25_ratio` | -128..127 | 0 | Controller box 25 |
| 253 | `box25_pol` | 0..1 | 0 | Controller box 25 |
| 254 | `box25_bank` | 0..25 | 0 | Controller box 25 |
| 255 | `box25_curve` | 0..31 | 0 | Controller box 25 |
| 256 | `box25_p1` | 0..127 | 5 | Controller box 25 |
| 257 | `box25_p2` | 0..127 | 0 | Controller box 25 |
| 258 | `box26_src` | 0..127 | 1 | Controller box 26 |
| 259 | `box26_dst` | 0..413 | 0 | Controller box 26 |
| 260 | `box26_ratio` | -128..127 | 0 | Controller box 26 |
| 261 | `box26_pol` | 0..1 | 0 | Controller box 26 |
| 262 | `box26_bank` | 0..25 | 0 | Controller box 26 |
| 263 | `box26_curve` | 0..31 | 0 | Controller box 26 |
| 264 | `box26_p1` | 0..127 | 5 | Controller box 26 |
| 265 | `box26_p2` | 0..127 | 0 | Controller box 26 |
| 266 | `box27_src` | 0..127 | 1 | Controller box 27 |
| 267 | `box27_dst` | 0..413 | 0 | Controller box 27 |
| 268 | `box27_ratio` | -128..127 | 0 | Controller box 27 |
| 269 | `box27_pol` | 0..1 | 0 | Controller box 27 |
| 270 | `box27_bank` | 0..25 | 0 | Controller box 27 |
| 271 | `box27_curve` | 0..31 | 0 | Controller box 27 |
| 272 | `box27_p1` | 0..127 | 5 | Controller box 27 |
| 273 | `box27_p2` | 0..127 | 0 | Controller box 27 |
| 274 | `box28_src` | 0..127 | 1 | Controller box 28 |
| 275 | `box28_dst` | 0..413 | 0 | Controller box 28 |
| 276 | `box28_ratio` | -128..127 | 0 | Controller box 28 |
| 277 | `box28_pol` | 0..1 | 0 | Controller box 28 |
| 278 | `box28_bank` | 0..25 | 0 | Controller box 28 |
| 279 | `box28_curve` | 0..31 | 0 | Controller box 28 |
| 280 | `box28_p1` | 0..127 | 5 | Controller box 28 |
| 281 | `box28_p2` | 0..127 | 0 | Controller box 28 |
| 282 | `box29_src` | 0..127 | 1 | Controller box 29 |
| 283 | `box29_dst` | 0..413 | 0 | Controller box 29 |
| 284 | `box29_ratio` | -128..127 | 0 | Controller box 29 |
| 285 | `box29_pol` | 0..1 | 0 | Controller box 29 |
| 286 | `box29_bank` | 0..25 | 0 | Controller box 29 |
| 287 | `box29_curve` | 0..31 | 0 | Controller box 29 |
| 288 | `box29_p1` | 0..127 | 5 | Controller box 29 |
| 289 | `box29_p2` | 0..127 | 0 | Controller box 29 |
| 290 | `box30_src` | 0..127 | 1 | Controller box 30 |
| 291 | `box30_dst` | 0..413 | 0 | Controller box 30 |
| 292 | `box30_ratio` | -128..127 | 0 | Controller box 30 |
| 293 | `box30_pol` | 0..1 | 0 | Controller box 30 |
| 294 | `box30_bank` | 0..25 | 0 | Controller box 30 |
| 295 | `box30_curve` | 0..31 | 0 | Controller box 30 |
| 296 | `box30_p1` | 0..127 | 5 | Controller box 30 |
| 297 | `box30_p2` | 0..127 | 0 | Controller box 30 |
| 298 | `box31_src` | 0..127 | 1 | Controller box 31 |
| 299 | `box31_dst` | 0..413 | 0 | Controller box 31 |
| 300 | `box31_ratio` | -128..127 | 0 | Controller box 31 |
| 301 | `box31_pol` | 0..1 | 0 | Controller box 31 |
| 302 | `box31_bank` | 0..25 | 0 | Controller box 31 |
| 303 | `box31_curve` | 0..31 | 0 | Controller box 31 |
| 304 | `box31_p1` | 0..127 | 5 | Controller box 31 |
| 305 | `box31_p2` | 0..127 | 0 | Controller box 31 |
| 306 | `box32_src` | 0..127 | 1 | Controller box 32 |
| 307 | `box32_dst` | 0..413 | 0 | Controller box 32 |
| 308 | `box32_ratio` | -128..127 | 0 | Controller box 32 |
| 309 | `box32_pol` | 0..1 | 0 | Controller box 32 |
| 310 | `box32_bank` | 0..25 | 0 | Controller box 32 |
| 311 | `box32_curve` | 0..31 | 0 | Controller box 32 |
| 312 | `box32_p1` | 0..127 | 5 | Controller box 32 |
| 313 | `box32_p2` | 0..127 | 0 | Controller box 32 |
| 314 | `tuning_scale` | 0..212 | 0 | Micro Tuning Scale |
| 315 | `tuning_root` | 0..11 | 0 | Micro Tuning Root |
| 316 | `el_pan_sw` | 0..1 | 1 | Element Pan Switch (1 on, 0 elements pan centred) |
| 317 | `key_box1_dst` | 0..58 | 0 | Key Controller Set 1 destination (0 off, 1-11 AWM2) |
| 318 | `key_box1_ratio` | -128..127 | 0 | Key Controller Set 1 ratio |
| 319 | `key_box1_pol` | 0..1 | 0 | Key Controller Set 1 polarity (0 unipolar, 1 bipolar) |
| 320 | `key_box1_bank` | 0..25 | 0 | Key Controller Set 1 curve bank |
| 321 | `key_box1_curve` | 0..31 | 0 | Key Controller Set 1 curve type |
| 322 | `key_box1_p1` | 0..127 | 5 | Key Controller Set 1 curve parameter 1 |
| 323 | `key_box1_p2` | 0..127 | 0 | Key Controller Set 1 curve parameter 2 |
| 324 | `key_box2_dst` | 0..58 | 0 | Key Controller Set 2 destination (0 off, 1-11 AWM2) |
| 325 | `key_box2_ratio` | -128..127 | 0 | Key Controller Set 2 ratio |
| 326 | `key_box2_pol` | 0..1 | 0 | Key Controller Set 2 polarity (0 unipolar, 1 bipolar) |
| 327 | `key_box2_bank` | 0..25 | 0 | Key Controller Set 2 curve bank |
| 328 | `key_box2_curve` | 0..31 | 0 | Key Controller Set 2 curve type |
| 329 | `key_box2_p1` | 0..127 | 5 | Key Controller Set 2 curve parameter 1 |
| 330 | `key_box2_p2` | 0..127 | 0 | Key Controller Set 2 curve parameter 2 |
| 331 | `key_box3_dst` | 0..58 | 0 | Key Controller Set 3 destination (0 off, 1-11 AWM2) |
| 332 | `key_box3_ratio` | -128..127 | 0 | Key Controller Set 3 ratio |
| 333 | `key_box3_pol` | 0..1 | 0 | Key Controller Set 3 polarity (0 unipolar, 1 bipolar) |
| 334 | `key_box3_bank` | 0..25 | 0 | Key Controller Set 3 curve bank |
| 335 | `key_box3_curve` | 0..31 | 0 | Key Controller Set 3 curve type |
| 336 | `key_box3_p1` | 0..127 | 5 | Key Controller Set 3 curve parameter 1 |
| 337 | `key_box3_p2` | 0..127 | 0 | Key Controller Set 3 curve parameter 2 |
| 338 | `key_box4_dst` | 0..58 | 0 | Key Controller Set 4 destination (0 off, 1-11 AWM2) |
| 339 | `key_box4_ratio` | -128..127 | 0 | Key Controller Set 4 ratio |
| 340 | `key_box4_pol` | 0..1 | 0 | Key Controller Set 4 polarity (0 unipolar, 1 bipolar) |
| 341 | `key_box4_bank` | 0..25 | 0 | Key Controller Set 4 curve bank |
| 342 | `key_box4_curve` | 0..31 | 0 | Key Controller Set 4 curve type |
| 343 | `key_box4_p1` | 0..127 | 5 | Key Controller Set 4 curve parameter 1 |
| 344 | `key_box4_p2` | 0..127 | 0 | Key Controller Set 4 curve parameter 2 |
| 345 | `plfo_loop` | 0..1 | 1 | Part LFO loop (1 repeats; 0 one cycle, then the value at its end) |
| 346 | `pair01_structure` | 0..4 | 0 | Paired-element `(0<->1)` structure (0 Off, 1 Sync, 2 Ring, 3 Xmod, 4 Booster) |
| 347 | `pair01_depth` | 0..127 | 64 | Paired-element `(0<->1)` structure depth |
| 348 | `pair23_structure` | 0..4 | 0 | Paired-element `(2<->3)` structure (0 Off, 1 Sync, 2 Ring, 3 Xmod, 4 Booster) |
| 349 | `pair23_depth` | 0..127 | 64 | Paired-element `(2<->3)` structure depth |
