namespace Transport

/-!
  # Formal Verification of Airport Infrastructure and Aviation Dynamics
  Mirrors `crates/transport-types/src/aviation.rs` and `crates/transport-world/src/aviation.rs`.
-/

/-- Classification of airport facility footprints. -/
inductive AirportType where
  | SmallAirfield
  | CityAirport
  | MetropolitanAirport
  | Heliport
  deriving DecidableEq, Repr

/-- Classification of aircraft aerodynamic categories. -/
inductive AircraftType where
  | SmallPropeller
  | PassengerJetliner
  | Helicopter
  deriving DecidableEq, Repr

/-- 3D aviation operational flight phase. -/
inductive FlightPhase where
  | ParkedGate
  | Taxiing
  | TakeoffRun
  | Climb
  | Cruising
  | Holding
  | Descent
  | Touchdown
  | InHangar
  deriving DecidableEq, Repr

/-- Minimum runway length required in tiles for safe operation. -/
def minRunwayLength (ac : AircraftType) : Nat :=
  match ac with
  | AircraftType.SmallPropeller => 4
  | AircraftType.PassengerJetliner => 6
  | AircraftType.Helicopter => 0

/-- Available runway length in tiles for an airport footprint. -/
def runwayLength (apt : AirportType) : Nat :=
  match apt with
  | AirportType.SmallAirfield => 4
  | AirportType.CityAirport => 6
  | AirportType.MetropolitanAirport => 8
  | AirportType.Heliport => 0

/-- Decidable compatibility predicate for aircraft landing at an airport. -/
def canLandAt (ac : AircraftType) (apt : AirportType) : Bool :=
  match ac with
  | AircraftType.Helicopter => true
  | AircraftType.SmallPropeller =>
    match apt with
    | AirportType.Heliport => false
    | _ => true
  | AircraftType.PassengerJetliner =>
    match apt with
    | AirportType.CityAirport | AirportType.MetropolitanAirport => true
    | _ => false

/-- Standard nominal flight level altitude for an operational phase. -/
def phaseAltitude (p : FlightPhase) : Nat :=
  match p with
  | FlightPhase.Cruising => 48
  | FlightPhase.Holding => 32
  | FlightPhase.Climb => 24
  | FlightPhase.Descent => 16
  | _ => 0

/-- Maximum terrain elevation ceiling in map generation. -/
def maxGroundElevation : Nat := 15

/-- Theorem 1: Cruising aircraft altitude strictly separates above maximum ground obstacle height. -/
theorem cruising_altitude_above_terrain (p : FlightPhase) (h : p = FlightPhase.Cruising ∨ p = FlightPhase.Holding) :
    phaseAltitude p > maxGroundElevation := by
  cases h with
  | inl h_cruise =>
    rw [h_cruise]
    dsimp [phaseAltitude, maxGroundElevation]
    decide
  | inr h_hold =>
    rw [h_hold]
    dsimp [phaseAltitude, maxGroundElevation]
    decide

/-- Theorem 2: Aircraft landing compatibility implies sufficient physical runway length for fixed-wing aircraft. -/
theorem runway_length_compatibility (ac : AircraftType) (apt : AirportType)
    (h_land : canLandAt ac apt = true) (h_not_vtol : ac ≠ AircraftType.Helicopter) :
    minRunwayLength ac ≤ runwayLength apt := by
  cases ac <;> cases apt
  · -- SmallPropeller, SmallAirfield
    dsimp [minRunwayLength, runwayLength]
    decide
  · -- SmallPropeller, CityAirport
    dsimp [minRunwayLength, runwayLength]
    decide
  · -- SmallPropeller, MetropolitanAirport
    dsimp [minRunwayLength, runwayLength]
    decide
  · -- SmallPropeller, Heliport (contradiction: cannot land)
    dsimp [canLandAt] at h_land
    contradiction
  · -- PassengerJetliner, SmallAirfield (contradiction: cannot land)
    dsimp [canLandAt] at h_land
    contradiction
  · -- PassengerJetliner, CityAirport
    dsimp [minRunwayLength, runwayLength]
    decide
  · -- PassengerJetliner, MetropolitanAirport
    dsimp [minRunwayLength, runwayLength]
    decide
  · -- PassengerJetliner, Heliport (contradiction)
    dsimp [canLandAt] at h_land
    contradiction
  · -- Helicopter cases are ruled out by h_not_vtol
    contradiction
  · contradiction
  · contradiction
  · contradiction

/-- Theorem 3: Jetliner cannot land at small commuter airfield or heliport. -/
theorem jetliner_requires_long_runway :
    canLandAt AircraftType.PassengerJetliner AirportType.SmallAirfield = false ∧
    canLandAt AircraftType.PassengerJetliner AirportType.Heliport = false := by
  constructor <;> rfl

/-- Theorem 4: Helicopter has VTOL capability and can land at every airport type. -/
theorem helicopter_lands_universally (apt : AirportType) :
    canLandAt AircraftType.Helicopter apt = true := by
  cases apt <;> rfl

/-- Runway reservation state: holds the vehicle ID of the current occupant, or none if clear. -/
def RunwaySlot := Option Nat

/-- Transition function for exclusive runway reservation. -/
def reserveRunway (slot : RunwaySlot) (vid : Nat) : Option RunwaySlot :=
  match slot with
  | none => some (some vid)
  | some occupant =>
    if occupant = vid then some (some vid)
    else none -- Reservation rejected: runway occupied by another aircraft

/-- Theorem 5: Runway Mutual Exclusion Invariant.
    If runway is occupied by aircraft `v1`, no different aircraft `v2 ≠ v1` can reserve the runway. -/
theorem runway_mutual_exclusion (v1 v2 : Nat) (h_diff : v1 ≠ v2) :
    reserveRunway (some v1) v2 = none := by
  dsimp [reserveRunway]
  split
  · rename_i h_eq
    exact False.elim (h_diff h_eq)
  · rfl

/-- Theorem 6: Clear runway always accepts an incoming reservation. -/
theorem clear_runway_accepts_reservation (vid : Nat) :
    reserveRunway none vid = some (some vid) := by
  rfl

end Transport
