# Provenance — calibrated constants and FormulaIds

AGENTS.md non-negotiable 1: every calibrated constant has a FormulaId and a row here. Sources
are the clean-room formula cards in the design paper (Appendix B) and the read-only audit
evidence index (Appendix A); nothing is copied from Millennium Dawn code or text. Coefficients
marked **authored** are original to Redline, locked by the named fixture and reviewed as part of
the owning pack's parity work.

All arithmetic is integer fixed point (`Cents` = 0.01, `Micro` = 10^-6, `Bps` = 1/10 000,
Q32.32 ratios), rounded half away from zero via `dzygar_core::{mul_bps, mul_micro, mul_q32,
div_round}`.

| FormulaId | Formula / constant | Value | Source | Fixture |
|---|---|---|---|---|
| `ECON.INTEREST_RATE` | `clamp(debt/GDP × 10 + 0.33 × policy_rate + 5 × threat + 0.1 × tension, 0.8, 50)` in percentage points → bps | floor 80, cap 5000 bps; coefficients 1000 bps/ratio, 3300, 500, 10 | Appendix B card 1; fixture: 0.60 / 5% / 0.8 / 0 → 1165 bps | `parity_economy.rs::parity_card1_interest_rate_fixture` |
| `ECON.WEEKLY_SERVICE` | `debt × 0.00019 × interest × fx_factor`, fx ≤ 2 | 0.00019 = 19 / 100 000; fx cap 20 000 bps | Appendix B card 1 | `parity_economy.rs::parity_card1_weekly_service_fixture` |
| `ECON.RESTRUCTURING` | `projected_service / revenue ≥ 0.75` → restructuring crisis flag | gate 7500 bps; annualised service = weekly × 52 | Appendix B card 2 | `parity_economy.rs::parity_card2_restructuring_boundary` |
| `ECON.INFLATION_ANNUAL` | `(π_q + π_q−1 + π_q−2 + π_q−3) / 4` | four-slot ring per country, recalculated on each quarterly print | Appendix B card 3 | `parity_economy.rs::parity_card3_inflation_formula_and_ring_average` |
| `ECON.INFLATION_QUARTER` | `π_q = 50 + 2 × (growth_q − potential_q) − 0.10 × (tax_rate − 3000) − 0.25 × (policy_rate − 400) + cycle_term − 0.05 × balance_bps + 0.02 × (fx − 10 000)` clamped `[−200, 2500]` bps | drivers: GDP growth, average tax rate, policy-rate gap, cycle stage, budget balance, currency strength; `cycle_term` Recovery −10 / Expansion 0 / Slowdown +15 / Recession −25 bps; neutral 400 bps policy, 3000 bps tax, 50 bps quarterly base | Appendix B card 3 names the six drivers; **coefficients authored** and locked here | `parity_economy.rs::parity_card3_inflation_formula_and_ring_average` |
| `ECON.GROWTH_QUARTER` | `potential_q + 0.01 × (stability − 5000) − 0.10 × service_burden_bps − 0.05 × max(policy_rate − 400, 0) + cycle_term + keyed shock` clamped `[−300, 400]` bps | shock = `substream(seed, tick, slot, 6).next_below(21) − 10`; cycle terms Recovery +10 / Expansion +5 / Slowdown −10 / Recession −25; `potential_q = potential_annual × 0.25` | **authored** clean-room growth rule | `parity_economy.rs::parity_growth_and_cycle_fixtures`, `parity_phase_quarterly_revision_pushes_inflation_ring` |
| `ECON.CYCLE_STAGE` | growth > potential + 25 → Expansion; > potential → Recovery; > 0 → Slowdown; else Recession | thresholds 25 bps | **authored** | `parity_economy.rs::parity_growth_and_cycle_fixtures` |
| `ECON.BUDGET_CLOSE` | monthly revenue `gdp × tax_rate / 12`, spending `revenue × baseline_spend_bps`, balance → treasury then debt | default envelope 9000 bps; balance recorded in bps of revenue | paper §12 "GDP, tax, envelopes, debt/interest" (**coefficients authored**) | `parity_economy.rs::parity_phase_monthly_budget_close_surplus_and_deficit` |
| `INFL.POOL` | `domestic_bps + Σ foreign_share_bps = 10 000` | pool 10 000 bps per owner | Appendix B card 4 | `parity_influence.rs::parity_pool_of_10000_bps_blocks_overflowing_spread` |
| `INFL.SLOTS` | 3 base + rank bonus → superpower 7, great 6, large 5, regional 4, minor 3 | — | Appendix B card 4 | `parity_influence.rs::parity_card4_rank_slots_modifiers_and_spread_amounts` |
| `INFL.RANK_MODIFIER` | power-rank influence modifier +50% superpower → −25% non-power | +5000 / +2500 / 0 / −1000 / −2500 bps | Appendix B card 4 | `parity_influence.rs::parity_card4_rank_slots_modifiers_and_spread_amounts` |
| `INFL.SPREAD` | manual spread: 50 PP, 30-day cooldown, +150 bps base × rank modifier | 50 PP; 30 days; 225 / 188 / 150 / 135 / 113 bps by rank | Appendix B card 4 | `parity_influence.rs::parity_manual_spread_*` |
| `INFL.GATES` | coup ≥ 50%, satellite ≥ 81% | 5000 bps, 8100 bps | Appendix B card 4 | `parity_influence.rs::parity_card4_gate_boundaries_coup_satellite_and_autonomy` |
| `INFL.AUTONOMY` | reduce autonomy: 50 PP, −12% autonomy, 30-day duration, 15-day cooldown, requires ≥ 5% share | 50 PP; ×0.88 per action; 30 d; 15 d; gate 500 bps | Appendix B card 4 (helpers + fixture; subject ladder action lands with Phase 2 diplomacy) | `parity_influence.rs::parity_card4_gate_boundaries_coup_satellite_and_autonomy` |
| `EV.HAZARD` | weekly `clamp(70 000 / mtth_eff, 0, 9000)` bps; monthly `300 000 / mtth_eff`; `mtth_eff = clamp(base × Π factor / 10 000, min, max)` | cap 9000 bps; roll `< p` from `substream(seed, tick, event_id, 2)` | Appendix B card 7 | `dzygar-events/src/hazard.rs` tests |
| `MODE.PROFILE` | Historical / Dynamic / Sandbox window pad, hazard curve, damping, gate tier, alt weight, historical prior, injectors | 0/5000/30 000 bps pad; damping 2500/10 000/5000; strict/standard/relaxed; injectors 0/1/4 | Paper §07 block 21 | `dzygar-data/src/mode.rs` test |
| `FIXED.O1–O5` | widen to i128, saturating narrow with debug assert, signed half-away rounding, saturating column adds, positive divisor | — | Paper §04 / Appendix B fixed-point table | `dzygar-core/src/fixed.rs` tests |

## Scenario data (`World::scenario_s12`)

The 12-nation / 60-state / 3-bloc slice is **authored game data**, not a calibration from the
audit: GDP, debt ratios, tax rates, stability, policy rates, threat/tension, FX factors, spending
envelopes and potential growth are original starting values chosen so the economy rules produce
visible divergence inside a 10-year horizon. They are ordinary starting conditions, covered by
the scenario and determinism tests rather than parity fixtures.
