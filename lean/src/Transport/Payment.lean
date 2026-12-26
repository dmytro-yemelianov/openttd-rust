namespace Transport.Payment

/-!
  # Formal Verification of the Delivery Payment Rule

  Mirrors `crates/transport-economy/src/payment.rs::delivery_revenue` and the
  coefficients it reads from `crates/transport-economy/src/tuning.rs`.

  ## Why `Nat`

  The Rust function computes in `i64` with *saturating* arithmetic over
  non-negative inputs (`u32` counts/distances/ticks, `u16`/`u8` cargo fields)
  and finishes with `raw.max(MIN_DELIVERY_REVENUE)`, so its result can never be
  negative and no intermediate can go below zero. `Nat` is therefore the
  faithful model of its range, and truncating `Nat` subtraction agrees with
  `i64` subtraction everywhere it is used below (the only subtraction is
  `PERCENT_BASE - penalty` with `penalty` capped at `MAX_PENALTY_PERCENT`, and
  `MAX_PENALTY_PERCENT < PERCENT_BASE`).

  `Nat` is unbounded where `i64` saturates, so these theorems describe the Rust
  function exactly as long as no intermediate product exceeds `i64::MAX`. That
  holds for every reachable input: with `count`, `distance` and `transit` all
  bounded by `u32::MAX`, `payment_factor` by `u16::MAX` and
  `payment_factor_percentage` by `u8::MAX`, the largest intermediate is
  `count * distance * factor * percentage < 2^32 * 2^32 * 2^16 * 2^8 = 2^88`,
  which *does* exceed `i64::MAX = 2^63 - 1`. Saturation is therefore reachable
  only for absurd inputs (billions of units over billions of tiles); see the
  "Concerns" note in the task report.

  ## Division order is part of the specification

  Integer division does not commute with multiplication, so the order in which
  `delivery_revenue` interleaves its multiplications and divisions is mirrored
  literally here rather than being algebraically simplified. In particular
  `... * percentage / 100 * decay / 1000 / 1000` is NOT the same function as
  `... * percentage * decay / 100_000_000`.
-/

/-! ## Tuning constants (mirrors `transport_economy::tuning`) -/

/-- `tuning::PERCENT_BASE`. A unit base, not a tunable. -/
def PERCENT_BASE : Nat := 100

/-- `tuning::PERMILLE_BASE`. A unit base, not a tunable. -/
def PERMILLE_BASE : Nat := 1000

/-- `tuning::REVENUE_SCALE_DIVISOR`. -/
def REVENUE_SCALE_DIVISOR : Nat := 1000

/-- `tuning::DEFAULT_PAYMENT_FACTOR`. -/
def DEFAULT_PAYMENT_FACTOR : Nat := 150

/-- `tuning::DEFAULT_PAYMENT_PERCENTAGE`. -/
def DEFAULT_PAYMENT_PERCENTAGE : Nat := 100

/-- `tuning::MAX_PENALTY_PERCENT`. -/
def MAX_PENALTY_PERCENT : Nat := 50

/-- `tuning::MIN_DELIVERY_REVENUE`. -/
def MIN_DELIVERY_REVENUE : Nat := 1

/-! ## The payment rule -/

/-- The payment-relevant fields of a cargo definition.
    Mirrors `transport_economy::payment::CargoPaymentParams`. -/
structure CargoPaymentParams where
  paymentFactor : Nat
  paymentFactorPercentage : Nat
  penaltyFactor : Nat
  deriving DecidableEq, Repr

/-- Zero means "unset, use the tuning default" -- mirrors
    `CargoPaymentParams::resolved`. -/
def resolvedFactor (c : CargoPaymentParams) : Nat :=
  if c.paymentFactor = 0 then DEFAULT_PAYMENT_FACTOR else c.paymentFactor

/-- Zero means "unset, use the tuning default" -- mirrors
    `CargoPaymentParams::resolved`. -/
def resolvedPercentage (c : CargoPaymentParams) : Nat :=
  if c.paymentFactorPercentage = 0 then DEFAULT_PAYMENT_PERCENTAGE
  else c.paymentFactorPercentage

/-- The penalty is capped at `MAX_PENALTY_PERCENT` so the decay can never reach
    zero -- mirrors `CargoPaymentParams::resolved`. -/
def resolvedPenalty (c : CargoPaymentParams) : Nat :=
  min c.penaltyFactor MAX_PENALTY_PERCENT

/-- Permille of the base payment retained after a given transit time, before
    the cargo's own penalty factor applies. Mirrors
    `payment::transit_decay_permille` reading `tuning::TRANSIT_DECAY_TABLE`,
    which is a linear scan returning the first entry whose exclusive upper
    bound the transit time is below. -/
def transitDecay (transit : Nat) : Nat :=
  if transit < 50 then 1300
  else if transit < 150 then 1100
  else if transit < 300 then 900
  else if transit < 600 then 600
  else 300

/-- The decay actually applied, after the cargo's penalty factor:
    `transit_decay_permille(t) * (PERCENT_BASE - penalty) / PERCENT_BASE`. -/
def effectiveDecay (transit : Nat) (c : CargoPaymentParams) : Nat :=
  transitDecay transit * (PERCENT_BASE - resolvedPenalty c) / PERCENT_BASE

/-- The `raw` local of `delivery_revenue`, with the multiplications and
    divisions in exactly the Rust order. -/
def rawRevenue (count distance transit : Nat) (c : CargoPaymentParams) : Nat :=
  count * max distance 1 * resolvedFactor c * resolvedPercentage c / PERCENT_BASE
    * effectiveDecay transit c / PERMILLE_BASE / REVENUE_SCALE_DIVISOR

/-- `transport_economy::payment::delivery_revenue`: zero units pay nothing, and
    any non-zero delivery pays at least `MIN_DELIVERY_REVENUE`. -/
def deliveryRevenue (count distance transit : Nat) (c : CargoPaymentParams) : Nat :=
  if count = 0 then 0 else max (rawRevenue count distance transit c) MIN_DELIVERY_REVENUE

/-! ## Cross-check against the Rust calibration

  `tuning::REVENUE_SCALE_DIVISOR`'s doc comment pins the calibration example:
  a 40 unit, 60 tile, promptly delivered haul of a default cargo pays 468.
  This is the Lean model computing the same number, by kernel evaluation. -/

/-- The default cargo definition: every field left at 0 by `Cargo::new`. -/
def defaultCargo : CargoPaymentParams := ⟨0, 0, 0⟩

theorem calibration_example :
    deliveryRevenue 40 60 10 defaultCargo = 468 := by
  decide

/-! ## Cross-check: one exact revenue value per decay bucket, plus a capped
    penalty

  `calibration_example` above only exercises `transit = 10`, which falls in
  the "< 50 ticks" bucket with a zero penalty factor -- so on its own it
  cannot notice a retuning of `TRANSIT_DECAY_TABLE`'s other four bands, or of
  `MAX_PENALTY_PERCENT`, and still describe a rule the Rust no longer
  implements. Each theorem below pins one bucket at its exclusive upper
  boundary (the sharpest point: a threshold shifted by even one tick flips
  the input into the next bucket and changes the result), holding
  `count = 40`, `distance = 60` and `defaultCargo` fixed throughout so only
  the decay term varies between them.

  Shared derivation for every `defaultCargo` case below, following
  `rawRevenue`'s exact left-to-right order (`resolvedFactor = 150`,
  `resolvedPercentage = 100`, so the `* percentage / PERCENT_BASE` step is
  always a no-op):
    40 * 60                         = 2,400
    2,400 * 150 (factor)            = 360,000
    360,000 * 100 (percentage)      = 36,000,000
    36,000,000 / 100 (PERCENT_BASE) = 360,000
    360,000 * decay                 = (varies by bucket)
    .../ 1000 (PERMILLE_BASE)       = (varies)
    .../ 1000 (REVENUE_SCALE_DIVISOR) = the pinned result
-/

/-- Bucket "< 50 ticks" (decay 1300), pinned at its boundary `transit = 49`
    rather than `calibration_example`'s `transit = 10` -- both must agree
    (the whole bucket carries the same decay), and the boundary point is the
    one a shifted threshold would actually disturb.
    360,000 * 1300 / 1000 / 1000 = 468,000,000 / 1000 / 1000 = 468. -/
theorem decay_bucket_under_50_ticks_pins_exact_revenue :
    deliveryRevenue 40 60 49 defaultCargo = 468 := by
  decide

/-- Bucket "< 150 ticks" (decay 1100), pinned at its boundary `transit = 149`.
    360,000 * 1100 / 1000 / 1000 = 396,000,000 / 1000 / 1000 = 396. -/
theorem decay_bucket_under_150_ticks_pins_exact_revenue :
    deliveryRevenue 40 60 149 defaultCargo = 396 := by
  decide

/-- Bucket "< 300 ticks" (decay 900), pinned at its boundary `transit = 299`.
    360,000 * 900 / 1000 / 1000 = 324,000,000 / 1000 / 1000 = 324. -/
theorem decay_bucket_under_300_ticks_pins_exact_revenue :
    deliveryRevenue 40 60 299 defaultCargo = 324 := by
  decide

/-- Bucket "< 600 ticks" (decay 600), pinned at its boundary `transit = 599`.
    360,000 * 600 / 1000 / 1000 = 216,000,000 / 1000 / 1000 = 216. -/
theorem decay_bucket_under_600_ticks_pins_exact_revenue :
    deliveryRevenue 40 60 599 defaultCargo = 216 := by
  decide

/-- The final "else" bucket (decay 300), pinned at `transit = 600` -- the
    first tick the "< 600" arm no longer covers, so this is the sharpest
    boundary point for the last table entry.
    360,000 * 300 / 1000 / 1000 = 108,000,000 / 1000 / 1000 = 108. -/
theorem decay_bucket_600_or_more_ticks_pins_exact_revenue :
    deliveryRevenue 40 60 600 defaultCargo = 108 := by
  decide

/-- A cargo whose `penaltyFactor` (99) exceeds `MAX_PENALTY_PERCENT` (50), so
    `resolvedPenalty` clamps it to exactly 50 -- the cap itself, not merely
    "some nonzero penalty". Retuning `MAX_PENALTY_PERCENT` changes this
    result, which is the point: `calibration_example`'s `penaltyFactor = 0`
    can never notice such a retune. -/
def penalizedCargo : CargoPaymentParams := ⟨150, 100, 99⟩

/-- Same `count`/`distance`/`transit = 49` (the "< 50 ticks" bucket, decay
    1300) as `decay_bucket_under_50_ticks_pins_exact_revenue`, but with
    `penalizedCargo`'s penalty clamped to 50 instead of 0:
      effectiveDecay = 1300 * (100 - 50) / 100 = 1300 * 50 / 100 = 650
      360,000 * 650 / 1000 / 1000 = 234,000,000 / 1000 / 1000 = 234. -/
theorem penalty_capped_at_max_pins_exact_revenue :
    deliveryRevenue 40 60 49 penalizedCargo = 234 := by
  decide

/-! ## Obligation 1: zero count pays nothing -/

/-- Delivering nothing earns nothing, for every distance, transit time and
    cargo. Mirrors the `zero_count_pays_nothing` Rust unit test. -/
theorem zero_count_pays_nothing (distance transit : Nat) (c : CargoPaymentParams) :
    deliveryRevenue 0 distance transit c = 0 := by
  simp [deliveryRevenue]

/-! ## Obligation 2: revenue is never negative -/

/-- Revenue is never negative. Trivial in `Nat` by construction -- and that is
    exactly the point: it records *why* `Nat` is the faithful model of the
    Rust `i64` result, which cannot go below zero either (the operands are all
    non-negative, the arithmetic saturates rather than wraps, and the result is
    clamped up to `MIN_DELIVERY_REVENUE`). -/
theorem revenue_nonneg (count distance transit : Nat) (c : CargoPaymentParams) :
    0 ≤ deliveryRevenue count distance transit c :=
  Nat.zero_le _

/-- The sharper statement that is not trivial in `Nat`: a non-empty delivery
    always pays at least `MIN_DELIVERY_REVENUE`, however stingy the cargo and
    however slow the trip. Mirrors the `one_unit_always_pays_at_least_one`
    Rust unit test. -/
theorem nonzero_count_pays_at_least_min (count distance transit : Nat)
    (c : CargoPaymentParams) (h : count ≠ 0) :
    MIN_DELIVERY_REVENUE ≤ deliveryRevenue count distance transit c := by
  simp only [deliveryRevenue, h, if_false]
  exact Nat.le_max_right _ _

/-! ## Obligation 3: the transit decay table is antitone -/

/-- The decay table never rewards a slower delivery: a longer transit time
    yields a decay factor no larger. This is the property
    `tuning::TRANSIT_DECAY_TABLE`'s doc comment asserts of its entries
    ("Values must be non-increasing for the monotonicity property to hold"). -/
theorem transitDecay_antitone {a b : Nat} (h : a ≤ b) :
    transitDecay b ≤ transitDecay a := by
  unfold transitDecay
  repeat (first | omega | split)

/-- The decay is bounded above by the table's best entry. -/
theorem transitDecay_le_max (transit : Nat) : transitDecay transit ≤ 1300 := by
  unfold transitDecay
  repeat (first | omega | split)

/-- The decay is never zero, so a delivery always earns *something* before the
    final clamp. Depends on the penalty cap: `MAX_PENALTY_PERCENT = 50` keeps
    at least half of the table entry. -/
theorem effectiveDecay_pos (transit : Nat) (c : CargoPaymentParams) :
    0 < effectiveDecay transit c := by
  have hd : 300 ≤ transitDecay transit := by
    unfold transitDecay
    repeat (first | omega | split)
  have hp : 50 ≤ PERCENT_BASE - resolvedPenalty c := by
    simp only [resolvedPenalty, MAX_PENALTY_PERCENT, PERCENT_BASE]
    omega
  have hprod : PERCENT_BASE ≤ transitDecay transit * (PERCENT_BASE - resolvedPenalty c) :=
    Nat.le_trans (by simp only [PERCENT_BASE]; omega) (Nat.mul_le_mul hd hp)
  exact Nat.div_pos hprod (by simp only [PERCENT_BASE]; omega)

/-- Penalty-free cargo keeps the whole table entry. -/
theorem effectiveDecay_no_penalty (transit : Nat) (c : CargoPaymentParams)
    (h : c.penaltyFactor = 0) :
    effectiveDecay transit c = transitDecay transit := by
  simp [effectiveDecay, resolvedPenalty, h, PERCENT_BASE, MAX_PENALTY_PERCENT]

/-- Lifted to the applied decay: a slower delivery keeps no more permille. -/
theorem effectiveDecay_antitone {a b : Nat} (c : CargoPaymentParams) (h : a ≤ b) :
    effectiveDecay b c ≤ effectiveDecay a c :=
  Nat.div_le_div_right (Nat.mul_le_mul (transitDecay_antitone h) (Nat.le_refl _))

/-! ## Obligation 4: revenue is monotone in the delivered count -/

theorem rawRevenue_monotone_in_count {a b : Nat} (distance transit : Nat)
    (c : CargoPaymentParams) (h : a ≤ b) :
    rawRevenue a distance transit c ≤ rawRevenue b distance transit c := by
  unfold rawRevenue
  exact Nat.div_le_div_right (Nat.div_le_div_right
    (Nat.mul_le_mul (Nat.div_le_div_right
      (Nat.mul_le_mul (Nat.mul_le_mul (Nat.mul_le_mul h (Nat.le_refl _)) (Nat.le_refl _))
        (Nat.le_refl _))) (Nat.le_refl _)))

/-- Delivering more units never pays less. Note this survives the two
    truncating divisions and the final `max _ MIN_DELIVERY_REVENUE` clamp: it
    is monotonicity in the weak (`≤`) sense, which is all integer division
    permits -- one extra unit of cargo can be rounded away entirely. -/
theorem revenue_monotone_in_count {a b : Nat} (distance transit : Nat)
    (c : CargoPaymentParams) (h : a ≤ b) :
    deliveryRevenue a distance transit c ≤ deliveryRevenue b distance transit c := by
  unfold deliveryRevenue
  have hr := rawRevenue_monotone_in_count distance transit c h
  split
  · exact Nat.zero_le _
  · next ha =>
    have hb : ¬ b = 0 := by omega
    simp only [hb, if_false]
    omega

/-! ## Obligation 5: revenue is antitone in transit time -/

theorem rawRevenue_antitone_in_transit (count distance : Nat) {a b : Nat}
    (c : CargoPaymentParams) (h : a ≤ b) :
    rawRevenue count distance b c ≤ rawRevenue count distance a c := by
  unfold rawRevenue
  exact Nat.div_le_div_right (Nat.div_le_div_right
    (Nat.mul_le_mul (Nat.le_refl _) (effectiveDecay_antitone c h)))

/-- A slower delivery never pays more. -/
theorem revenue_antitone_in_transit (count distance : Nat) {a b : Nat}
    (c : CargoPaymentParams) (h : a ≤ b) :
    deliveryRevenue count distance b c ≤ deliveryRevenue count distance a c := by
  unfold deliveryRevenue
  have hr := rawRevenue_antitone_in_transit count distance c h
  split
  · exact Nat.zero_le _
  · omega

/-! ## Bonus: revenue is monotone in distance

  `delivery_revenue`'s own doc comment claims "Non-decreasing in `count` and
  `distance`", so the distance half is discharged here too. -/

theorem revenue_monotone_in_distance (count transit : Nat) {a b : Nat}
    (c : CargoPaymentParams) (h : a ≤ b) :
    deliveryRevenue count a transit c ≤ deliveryRevenue count b transit c := by
  have hraw : rawRevenue count a transit c ≤ rawRevenue count b transit c := by
    unfold rawRevenue
    have hm : max a 1 ≤ max b 1 := by omega
    exact Nat.div_le_div_right (Nat.div_le_div_right
      (Nat.mul_le_mul (Nat.div_le_div_right
        (Nat.mul_le_mul (Nat.mul_le_mul (Nat.mul_le_mul (Nat.le_refl _) hm) (Nat.le_refl _))
          (Nat.le_refl _))) (Nat.le_refl _)))
  unfold deliveryRevenue
  split
  · exact Nat.zero_le _
  · omega

end Transport.Payment
