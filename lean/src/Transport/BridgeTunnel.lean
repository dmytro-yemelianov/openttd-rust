namespace Transport

/-!
  # Formal Verification of Elevated Bridge and Subterranean Tunnel Spans
  Mirrors `crates/transport-types/src/bridge_tunnel.rs` and `crates/transport-world/src/bridge_tunnel.rs`.
-/

/-- 2D discrete integer coordinate point for map tiles. -/
structure Point where
  x : Int
  y : Int
  deriving DecidableEq, Repr

/-- Principal coordinate alignment of a bridge or tunnel. -/
inductive BridgeAxis where
  | AxisX : BridgeAxis
  | AxisY : BridgeAxis
  deriving DecidableEq, Repr

/-- Collinear alignment predicate along the given axis. -/
def collinear (axis : BridgeAxis) (p1 p2 : Point) : Prop :=
  match axis with
  | BridgeAxis.AxisX => p1.y = p2.y
  | BridgeAxis.AxisY => p1.x = p2.x

/-- Theorem: Collinearity along an axis is symmetric. -/
theorem collinear_symm (axis : BridgeAxis) (p1 p2 : Point) (h : collinear axis p1 p2) :
    collinear axis p2 p1 := by
  cases axis <;> exact h.symm

/-- Measured length of a span between two endpoints along its axis. -/
def spanLength (axis : BridgeAxis) (p1 p2 : Point) : Nat :=
  match axis with
  | BridgeAxis.AxisX => (p2.x - p1.x).natAbs
  | BridgeAxis.AxisY => (p2.y - p1.y).natAbs

/-- Theorem: Span length is symmetric between endpoints. -/
theorem span_length_symm (axis : BridgeAxis) (p1 p2 : Point) :
    spanLength axis p1 p2 = spanLength axis p2 p1 := by
  cases axis
  · dsimp [spanLength]
    rw [← Int.natAbs_neg (p2.x - p1.x), Int.neg_sub]
  · dsimp [spanLength]
    rw [← Int.natAbs_neg (p2.y - p1.y), Int.neg_sub]

/-- Number of intermediate tiles between ramp endpoints. -/
def intermediateCount (length : Nat) : Nat :=
  length - 1

/-- Predicate: tile `mid` lies strictly between `p1` and `p2` along axis `AxisX`. -/
def isIntermediateX (p1 p2 mid : Point) : Prop :=
  p1.y = p2.y ∧ mid.y = p1.y ∧ p1.x < mid.x ∧ mid.x < p2.x

/-- Predicate: tile `mid` lies strictly between `p1` and `p2` along axis `AxisY`. -/
def isIntermediateY (p1 p2 mid : Point) : Prop :=
  p1.x = p2.x ∧ mid.x = p1.x ∧ p1.y < mid.y ∧ mid.y < p2.y

/-- Subterranean tunnel portal reciprocity.
    If portal A at `p1` connects to portal B at `p2` with coordinate offset `dx`,
    then portal B at `p2` connects to portal A at `p1` with offset `-dx`. -/
theorem tunnel_portal_offset_reciprocity (p1 p2 : Point) :
    p2.x - p1.x = - (p1.x - p2.x) ∧ p2.y - p1.y = - (p1.y - p2.y) := by
  constructor
  · rw [Int.neg_sub]
  · rw [Int.neg_sub]

end Transport
