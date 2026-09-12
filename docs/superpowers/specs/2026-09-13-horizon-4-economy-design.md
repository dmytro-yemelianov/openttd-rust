# Horizon 4: Economy and Competition Depth

Date: 2026-09-13
Status: Approved design, ready for implementation planning
Predecessors: Horizon 1 (water slice), Horizon 2 (rail, industry, web/AI), Horizon 3 (road, bridges/tunnels, aviation)

## 1. Purpose

Horizons 1-3 built five transport modes on a deterministic microkernel. The world
they move cargo through does not yet push back: delivery pays a flat rate, running
costs are a token deduction, station ratings move by a fixed step, and a company
cannot go broke. Horizon 4 makes the economy the thing that constrains play -
revenue that depends on how well you serve, costs that punish idle assets, demand
that responds to service quality, and competitors that live under the same rules
and can lose.

## 2. Decisions taken

| Decision | Choice | Consequence |
|---|---|---|
| Fidelity | Our own tuned design, not an upstream port | Coefficients are ours; correctness is established by Lean proofs and property tests, not by `tools/compare_cpp_rust.py` traces |
| Scope | All four pillars (revenue/costs, finance lifecycle, demand loops, AI) | Sequenced as four work packages with hard dependencies |
| Arithmetic | Integer-only for all economy maths | Every money, rating, production and growth value is integer or fixed-point; existing `f32` vehicle physics stays as it is |
| Time | A real calendar type | `Date` derived from `Ticks`; replaces tick-modulo periods and wires up `Engine.introduction_date` |
| Exposure | Core plus telemetry | No new UI; results surface through `transport-api` projections and `transport-dashboard` |

### Non-goals

- No upstream trace parity for economy values. The oracle harness stays for movement.
- No new UI in `web/` beyond what existing telemetry already renders.
- No conversion of vehicle physics floats (`train.rs`, `road.rs`, `aviation.rs`) to
  fixed point. Recorded as a known gap, not addressed here.
- No multiplayer, savegame compatibility or NewGRF work.

## 3. Architecture

### 3.1 New crate: `transport-economy`

```
transport-sim          drivers read World, call rules, stage intents
      | depends on
transport-economy      pure integer rules + tuning tables (no World access)
      | depends on
transport-types        Money, Ticks, Date, CargoType, ...
```

The crate depends on `transport-types` only. It must not depend on
`transport-world` or `transport-sim`. Every public item is a pure function or a
plain parameter struct: inputs in, values out, no mutation, no I/O, no
collections owned by the simulation. This is what lets the same function be
called by the driver that pays a company and by the AI that is deciding whether a
route is worth building - the AI cannot drift from the real economy because it is
literally the same code.

Modules:

| Module | Responsibility |
|---|---|
| `payment.rs` | Delivery revenue from count, distance, transit time, cargo factors |
| `costs.rs` | Running costs per mode, purchase price, depreciation and resale, infrastructure maintenance, construction costs |
| `finance.rs` | Loan ceiling, interest accrual, company valuation, performance rating, insolvency predicate |
| `rating.rs` | Station rating from waiting time, service frequency, vehicle age, cargo age |
| `production.rs` | Industry production response to transported share; open and close thresholds |
| `growth.rs` | Town growth and decline from service fulfilment and goods supplied |
| `tuning.rs` | Every coefficient as a named `const`. No magic numbers in rule modules |

### 3.2 Data flow

The five-phase DCM cycle is unchanged; no new phase is introduced.

1. **Solvers** - unchanged.
2. **Drivers** - `LogisticsDriver`, on delivery, calls `payment::delivery_revenue`
   and stages `CreditRevenue`, replacing the flat `Money(amount * 10)` at
   `crates/transport-sim/src/drivers/logistics.rs:78`. `EconomyDriver` accrues
   per-vehicle running costs and infrastructure maintenance, replacing the flat
   `Money(1)` per vehicle per 100 ticks at
   `crates/transport-sim/src/drivers/economy.rs:45`.
3. **Drivers, on calendar period boundaries** - interest accrual, quarterly
   statement, valuation, insolvency check, rating update, production response and
   town growth.
4. **Commit** - all effects are staged as `KernelIntent`s under a
   `CapabilityToken::Company`, inheriting the existing guarantee that a rejected
   intent mutates nothing.
5. **Egress** - new economy events on the existing bus for `transport-api` and
   `transport-dashboard`.

New `KernelIntent` variants (`crates/transport-sim/src/kernel/intent.rs:7`):
`AdjustLoan`, `AccrueInterest`, `SetStationRating`, `AdjustProduction`,
`DeclareBankrupt`, `CloseIndustry`, `AdjustTownGrowth`.

### 3.3 Existing fields this design wires up

These already exist and are read by nothing. The design connects them rather than
introducing parallel concepts:

- `Engine.cost` and `Engine.running_cost` - `crates/transport-world/src/definitions.rs:16-17`
- `Engine.introduction_date`, `Engine.retirement_date` - `definitions.rs:19-20`
- `Cargo.payment_factor`, `payment_factor_percentage`, `penalty_factor` - `definitions.rs:63-65`, all defaulting to 0
- `compute_cargo_payment` - `crates/transport-sim/src/cargo.rs:221`, moves into `transport-economy::payment`

### 3.4 Existing types this design extends

`Company` (`crates/transport-world/src/entities.rs:11`) currently holds only `id`,
`name`, `money`, `color`. It gains:

```rust
pub loan: Money,                         // outstanding principal
pub value: Money,                        // cached valuation, recomputed per quarter
pub performance_rating: u16,             // 0..=1000
pub history: [FinancialResult; 8],       // rolling 8 quarters, fixed size, no allocation
pub bankrupt_at: Option<Date>,
```

`FinancialResult` is a new plain struct in `transport-world`: period, revenue,
running costs, interest paid, construction spend, profit, cargo delivered.

## 4. Work packages

Dependency order below. P1 is the foundation; P2 and P3 each depend on P1 but not
on each other; P4 depends on all three. Each package is one task card under `memory/tasks/`, one
entry in `memory/state.json`, and one commit, matching how Horizons 1-3 were run.

### P1 - Revenue and running costs

Foundation; every later package reads from it.

- `payment::delivery_revenue(count, distance, transit_ticks, cargo: CargoPaymentParams) -> Money`.
  Integer-only. Reads the `Cargo` factors instead of taking a bare `base_price`.
  Replaces the three-step speed factor in `compute_cargo_payment` with a monotonic
  decay table from `tuning.rs`.
- `costs::running_cost(kind, engine_running_cost, age, period) -> Money` charged
  per calendar period per vehicle, by mode.
- `costs::depreciated_value(purchase_price, age) -> Money` and
  `costs::resale_value(...)`, so selling and bankruptcy disposal have a defined price.
- `costs::infrastructure_maintenance(counts) -> Money` over rail tiles, road tiles,
  stations, airports, bridges and tunnels, charged per period.
- `costs::construction_cost(...)` wired into `BuildBridge`, `BuildTunnel` and
  `BuildAirport`, which currently build for free with no cost check at all.
  `BuildRail`, `BuildRoad`, `BuildStation` and `PurchaseVehicle` already charge and
  already return `InsufficientFunds`; they move to the shared cost table.

Acceptance: a company with idle vehicles loses money over time; a company running a
well-served short route profits; every construction command debits and can fail with
`InsufficientFunds` without mutating state.

### P2 - Company finance lifecycle

- `transport-types/src/calendar.rs`: `Date { year: u16, month: u8, day: u8 }`,
  conversion from `Ticks` with a fixed epoch and a `TICKS_PER_DAY` constant, plus
  `Period` boundary helpers for day, month, quarter and year. Replaces the
  `tick % N` monthly cycle in `Simulator::process_monthly_industry_cycle`
  (`crates/transport-sim/src/lib.rs:2855`).
- `finance::max_loan(company_value) -> Money` in fixed increments.
- `finance::accrue_interest(loan, rate_basis_points, periods) -> Money`, integer
  basis points, never negative.
- `finance::company_value(cash, fleet_value, infrastructure_value, loan) -> Money`.
- `finance::performance_rating(inputs) -> u16` in `0..=1000`.
- `finance::is_insolvent(cash, loan, consecutive_negative_quarters) -> bool`.
- New commands `TakeLoan` and `RepayLoan`, with typed failures
  `LoanCeilingExceeded` and the existing `InsufficientFunds`.
- Bankruptcy consequence: vehicles sold at resale value, infrastructure released,
  company marked bankrupt. Disposal iterates in `CompanyID` then entity-ID order -
  never `HashMap` order - per `memory/safeguards.md`.

Acceptance: a company can borrow up to its ceiling and not beyond; interest
compounds identically across a save/load cycle; an insolvent company is wound up
deterministically and the world stays consistent.

### P3 - Demand feedback loops

- `rating::station_rating(time_since_pickup, last_speed, last_age, waiting, periods_since_service) -> u8`,
  replacing the flat `+10` on pickup and `-1` per tick decay in `GoodsEntry`
  (`crates/transport-world/src/definitions.rs:138-152`).
- Rating gates supply: industries and towns hand cargo to a station in proportion
  to its rating, so poor service starves the route.
- `production::next_production(base_quota, transported_share, history) -> u16`,
  extending `Industry::update_production_fluctuation`
  (`crates/transport-world/src/industry.rs:152`), plus close and open thresholds.
- `growth::evaluate(fulfilment_permille, goods_supplied, history) -> GrowthOutcome`
  covering decline as well as growth, feeding `Town::evaluate_growth`
  (`crates/transport-world/src/town.rs:124`).
- `Town::fulfillment_ratio`'s `f64` becomes `fulfillment_permille: u16`. It feeds
  money, so the integer-only rule applies. Vehicle physics floats are untouched.

Acceptance: a well-served industry raises production; an unserved one declines and
eventually closes; a town with poor service stops growing and then shrinks; all of
it reproduces bit-identically from the same seed.

### P4 - Multi-modal AI competitors

- `AiCompanyDriver` (`crates/transport-sim/src/drivers/ai.rs`) gains route
  evaluation that calls `transport-economy` directly: expected revenue from
  `payment::delivery_revenue` minus `costs::` for the candidate fleet and
  infrastructure.
- Mode selection by distance and cargo class across ship, rail, road and air.
- Budget-aware construction, including taking loans within the P2 ceiling.
- AI companies are subject to the same insolvency predicate and bankruptcy path.
- Multiple AI companies per scenario. Difficulty is a `tuning.rs` parameter set,
  not a separate code path.

Acceptance: an AI company builds a profitable route without hand-holding, competes
for the same cargo as the player, and goes bankrupt when it overextends. Two runs
from one seed produce identical AI decisions.

## 5. Determinism and arithmetic rules

Binding on every line of `transport-economy`:

- Integer or fixed-point only. No `f32`/`f64` in the crate. Ratios are permille or
  basis points.
- Checked or saturating arithmetic for `Money`, `CargoAmount` and `Ticks`. No
  wrapping, no panics, per `memory/safeguards.md`.
- No iteration over `HashMap` order to drive outcomes. Sort by ID or use ordered
  collections.
- Rules are pure: same inputs, same outputs, no interior mutability, no clock, no
  RNG. Where randomness is needed (industry opening, AI jitter) the seeded PRNG
  stays in `transport-sim` and the drawn value is passed into the rule as an
  argument.
- Every coefficient lives in `tuning.rs` as a named `const`.

## 6. Verification

**Rust tests**
- Unit tests per rule module, exercised with plain values and no `World`.
- Property tests with `proptest` (declared at `Cargo.toml:31`, currently unused by
  any crate - this is its first use):
  revenue is non-decreasing in count and non-increasing in transit time; loan never
  exceeds ceiling; interest is never negative; rating stays in `0..=255`; production
  stays within bounds; company money never silently wraps.
- Integration tests in `transport-sim`, one per work package.
- A replay test: identical seed and command log produce an identical ledger.
- A `transport-orm` round trip covering loans, history ring and ratings.

**Lean 4 proofs** - new modules `lean/src/Transport/{Payment,Finance,Rating,Production}.lean`,
imported by `Transport.lean` so `tools/check_lean_coverage.py` enforces that they
compile and stay free of `sorry`:

| Module | Obligations |
|---|---|
| `Payment` | Monotone in count; non-increasing in transit time; never negative; zero count pays zero |
| `Finance` | Loan never exceeds ceiling; interest non-negative; valuation monotone in cash; insolvency predicate is stable under repayment |
| `Rating` | Bounded in `0..=255`; improves on service, decays without it |
| `Production` | Bounded and non-negative; closure threshold is absorbing |

**Telemetry** - `transport-dashboard` gains per-cargo and per-mode ledger lines,
loan and interest series, and company value and rating series, through the existing
RRD rings and the Prometheus and JSON exporters. `transport-cli` prints the
quarterly statement. No new UI.

**Gates** - unchanged and all must stay green: `cargo clippy --workspace --locked
--all-targets -- -D warnings`, `cargo test --workspace --locked`, `lake build`,
`python3 tools/check_lean_coverage.py`, `python3 tools/test_ctx.py`.

## 7. Risks

| Risk | Mitigation |
|---|---|
| Tuning coefficients produce an unplayable economy | All coefficients in `tuning.rs`; scenario-level integration tests assert a reference route is profitable and an idle fleet is not |
| Bankruptcy disposal corrupts world invariants | Disposal is a staged intent sequence under the existing rollback guarantee; an integration test asserts invariants after a forced bankruptcy |
| AI becomes slow at scale | AI evaluation is bounded per tick and budgeted like the existing pathfinding budget, which already has a Lean module |
| Economy state breaks snapshot compatibility | New `Company` fields use `#[serde(default)]`, matching how Horizon 2 and 3 fields were added |
| `transport-sim/src/lib.rs` grows further | Rules live in the new crate; drivers stay thin. No economy maths is added to `lib.rs` |

## 8. Implementation order

P1 first, then P2 and P3 in either order (they are independent of each other once
P1 has landed), then P4, which requires all three. One commit per package, with
every gate green at each step. Each package gets its own implementation plan; this
spec is planned one package at a time rather than as a single plan.
