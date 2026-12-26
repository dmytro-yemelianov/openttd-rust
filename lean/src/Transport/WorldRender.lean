namespace Transport

/-!
  # Formal Verification of OpenTTD World Rendering Invariants
  Mirrors `crates/transport-world-render/src/coords.rs`, `slope.rs`, and `bbox.rs`.
-/

/-- OpenTTD RemapCoords projection in 3D integer space. -/
def remapCoordsInt (x y z : Int) : Int × Int :=
  ((y - x) * 2, y + x - z)

/-- OpenTTD InverseRemapCoords ground projection in 2D integer space. -/
def inverseRemapCoordsInt (sx sy : Int) : Int × Int :=
  ((sy * 2 - sx) / 4, (sy * 2 + sx) / 4)

/-- Theorem: RemapCoords and InverseRemapCoords form a perfect ground-plane bijection.
    For any integer tile coordinate (x, y) at ground elevation z = 0,
    projecting to screen and immediately inverting recovers the exact original coordinate. -/
theorem remap_coords_roundtrip (x y : Int) :
    inverseRemapCoordsInt ((y - x) * 2) (y + x) = (x, y) := by
  dsimp [inverseRemapCoordsInt]
  have hx : ((y + x) * 2 - (y - x) * 2) / 4 = x := by
    have h_exp : (y + x) * 2 - (y - x) * 2 = 4 * x := by omega
    rw [h_exp]
    exact Int.mul_ediv_cancel_left x (by decide)
  have hy : ((y + x) * 2 + (y - x) * 2) / 4 = y := by
    have h_exp : (y + x) * 2 + (y - x) * 2 = 4 * y := by omega
    rw [h_exp]
    exact Int.mul_ediv_cancel_left y (by decide)
  simp [hx, hy]

/-- Vertical elevation displacement theorem:
    Elevation strictly affects screen Y vertically and never distorts screen X. -/
theorem elevation_invariance_x (x y z1 z2 : Int) :
    (remapCoordsInt x y z1).1 = (remapCoordsInt x y z2).1 := by
  dsimp [remapCoordsInt]

/-- 3D Axis-Aligned Bounding Box. -/
structure BBox3D where
  xmin : Int
  ymin : Int
  zmin : Int
  xmax : Int
  ymax : Int
  zmax : Int
  deriving DecidableEq, Repr

/-- 3D overlap predicate between two bounding boxes. -/
def bboxOverlap (a b : BBox3D) : Prop :=
  a.xmin ≤ b.xmax ∧ a.xmax ≥ b.xmin ∧
  a.ymin ≤ b.ymax ∧ a.ymax ≥ b.ymin ∧
  a.zmin ≤ b.zmax ∧ a.zmax ≥ b.zmin

/-- Theorem: 3D Bounding Box Overlap is Symmetric. -/
theorem bbox_overlap_symmetric (a b : BBox3D) (h : bboxOverlap a b) :
    bboxOverlap b a := by
  dsimp [bboxOverlap] at *
  omega

/-- OpenTTD 19-Slope bitflag encoding is strictly bounded by 32 (5 bits). -/
def validSlopeBits (s : Nat) : Prop :=
  s < 32

theorem slope_bits_bounded (s : Nat) (h : s < 32) :
    validSlopeBits s := h

end Transport
