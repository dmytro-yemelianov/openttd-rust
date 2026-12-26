namespace Transport.Payment

/-!
  # Formal Verification of the Delivery Payment Rule

  Mirrors `crates/transport-economy/src/payment.rs`: `time_factor`,
  `transported_goods_income` and `delivery_revenue`. That Rust is a port of
  OpenTTD's `GetTransportedGoodsIncome` (economy.cpp) and is compared with the
  real C++ on recorded cases (`tests/oracle/cargo_income.tsv`); this file proves
  properties of the rule for every input.

  ## Why `Nat`

  Every input is unsigned and the Rust clamps each difference at zero, except
  `over_max`, which is only used when it is positive. Truncating `Nat`
  subtraction therefore gives the same value wherever a value is used. `Nat` is
  unbounded where the Rust `i64` saturates, so the theorems describe the Rust as
  long as the product stays below `2^63` (OpenTTD itself wraps at 32 bits).
-/

/-- `tuning::CARGO_AGING_TICKS`. -/
def CARGO_AGING_TICKS : Nat := 185

/-- What a cargo pays. Mirrors `CargoPaymentParams`. -/
structure CargoPaymentParams where
  initialPayment : Nat
  firstPeriods : Nat
  secondPeriods : Nat
  deriving DecidableEq, Repr

def overFirst (c : CargoPaymentParams) (periods : Nat) : Nat := periods - c.firstPeriods

/-- Periods beyond the point where the linear part ends (0 before it). -/
def overMax (c : CargoPaymentParams) (periods : Nat) : Nat :=
  if c.secondPeriods > 224 then overFirst c periods - 224
  else 2 * overFirst c periods - c.secondPeriods - 224

/-- `time_factor`: the share of the payment that is left, in 1/16 of OpenTTD's factor. -/
def timeFactor (c : CargoPaymentParams) (periods : Nat) : Nat :=
  if overMax c periods > 0 then max (15872 / (overMax c periods + 32)) 1
  else max (255 - overFirst c periods - (overFirst c periods - c.secondPeriods)) 31 * 16

/-- `transported_goods_income`; `/ 2^25` is the shift of the Rust. -/
def income (pieces distance periods : Nat) (c : CargoPaymentParams) : Nat :=
  distance * timeFactor c periods * pieces * c.initialPayment / 33554432

/-- `delivery_revenue`. -/
def deliveryRevenue (count distance transit : Nat) (c : CargoPaymentParams) : Nat :=
  income count distance (transit / CARGO_AGING_TICKS) c

/-! ## Cross-check with values that the real OpenTTD gave

  Lines of `tests/oracle/cargo_income.tsv`, one per part of the time factor. -/

def passengers : CargoPaymentParams := ⟨3185, 0, 24⟩
def coal : CargoPaymentParams := ⟨5916, 7, 255⟩

/-- The time factor is constant. -/
theorem openttd_passengers_0_periods : income 100 400 0 passengers = 15491 := by decide

/-- The time factor is falling by 2. -/
theorem openttd_passengers_60_periods : income 100 400 60 passengers = 9659 := by decide

/-- The time factor is 1/x. -/
theorem openttd_passengers_200_periods : income 100 400 200 passengers = 326 := by decide

/-- The time factor is falling by 1. -/
theorem openttd_coal_20_periods : income 100 400 20 coal = 27306 := by decide

/-- The time factor is 1/x. -/
theorem openttd_coal_255_periods : income 100 400 255 coal = 1995 := by decide

/-! ## The time factor never rewards a slower delivery -/

theorem overMax_monotone (c : CargoPaymentParams) {a b : Nat} (h : a ≤ b) :
    overMax c a ≤ overMax c b := by
  unfold overMax overFirst
  split <;> omega

theorem timeFactor_pos (c : CargoPaymentParams) (periods : Nat) : 0 < timeFactor c periods := by
  unfold timeFactor
  split <;> omega

theorem timeFactor_antitone (c : CargoPaymentParams) {a b : Nat} (h : a ≤ b) :
    timeFactor c b ≤ timeFactor c a := by
  have hm := overMax_monotone c h
  have hf : overFirst c a ≤ overFirst c b := by unfold overFirst; omega
  unfold timeFactor
  by_cases hb : overMax c b > 0
  · by_cases ha : overMax c a > 0
    · -- both on the 1/x part
      have hd : 15872 / (overMax c b + 32) ≤ 15872 / (overMax c a + 32) :=
        Nat.div_le_div_left (by omega) (by omega)
      simp only [ha, hb, if_true]
      omega
    · -- from the linear part (at least 31 * 16 = 496) to the 1/x part (at most 15872 / 32 = 496)
      have hd : 15872 / (overMax c b + 32) ≤ 15872 / 32 :=
        Nat.div_le_div_left (by omega) (by omega)
      simp only [ha, hb, if_true, if_false]
      omega
  · have ha : ¬ overMax c a > 0 := by omega
    simp only [ha, hb, if_false]
    omega

/-! ## Revenue -/

/-- Delivering nothing earns nothing. -/
theorem zero_count_pays_nothing (distance transit : Nat) (c : CargoPaymentParams) :
    deliveryRevenue 0 distance transit c = 0 := by
  simp [deliveryRevenue, income]

/-- Delivering more units never pays less. -/
theorem revenue_monotone_in_count {a b : Nat} (distance transit : Nat)
    (c : CargoPaymentParams) (h : a ≤ b) :
    deliveryRevenue a distance transit c ≤ deliveryRevenue b distance transit c :=
  Nat.div_le_div_right (Nat.mul_le_mul (Nat.mul_le_mul (Nat.le_refl _) h) (Nat.le_refl _))

/-- Carrying further never pays less. -/
theorem revenue_monotone_in_distance (count transit : Nat) {a b : Nat}
    (c : CargoPaymentParams) (h : a ≤ b) :
    deliveryRevenue count a transit c ≤ deliveryRevenue count b transit c :=
  Nat.div_le_div_right (Nat.mul_le_mul (Nat.mul_le_mul (Nat.mul_le_mul h (Nat.le_refl _))
    (Nat.le_refl _)) (Nat.le_refl _))

/-- A slower delivery never pays more. -/
theorem revenue_antitone_in_transit (count distance : Nat) {a b : Nat}
    (c : CargoPaymentParams) (h : a ≤ b) :
    deliveryRevenue count distance b c ≤ deliveryRevenue count distance a c :=
  Nat.div_le_div_right (Nat.mul_le_mul (Nat.mul_le_mul (Nat.mul_le_mul (Nat.le_refl _)
    (timeFactor_antitone c (Nat.div_le_div_right h))) (Nat.le_refl _)) (Nat.le_refl _))

end Transport.Payment
