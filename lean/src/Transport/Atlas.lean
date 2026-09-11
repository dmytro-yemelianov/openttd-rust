namespace Transport

/-!
  # Formal Verification of Sprite Atlas & Alpha Blending Invariants
  Mirrors `crates/transport-render/src/atlas.rs` and `crates/transport-render/src/software.rs`.
-/

/-- Integer alpha blend equation used in SoftwareFramebuffer:
    blend(s, d, a) = (s * a + d * (255 - a)) / 255 -/
def blendChannel (s d a : Nat) : Nat :=
  (s * a + d * (255 - a)) / 255

/-- Theorem: Integer Alpha Compositing Boundedness.
    For any source channel s ≤ 255, destination channel d ≤ 255, and alpha weight a ≤ 255,
    the resulting blended channel is strictly bounded by 255 (no integer overflow/wrapping). -/
theorem blend_channel_upper_bound (s d a : Nat) (hs : s ≤ 255) (hd : d ≤ 255) (ha : a ≤ 255) :
    blendChannel s d a ≤ 255 := by
  dsimp [blendChannel]
  have h1 : s * a ≤ 255 * a := Nat.mul_le_mul_right a hs
  have h2 : d * (255 - a) ≤ 255 * (255 - a) := Nat.mul_le_mul_right (255 - a) hd
  have h_sum : s * a + d * (255 - a) ≤ 255 * a + 255 * (255 - a) := Nat.add_le_add h1 h2
  have h_distrib : 255 * a + 255 * (255 - a) = 255 * (a + (255 - a)) := by
    rw [Nat.mul_add 255 a (255 - a)]
  have h_sub_add : a + (255 - a) = 255 := Nat.add_sub_of_le ha
  rw [h_distrib, h_sub_add] at h_sum
  have h_div : (s * a + d * (255 - a)) / 255 ≤ (255 * 255) / 255 := Nat.div_le_div_right h_sum
  have h_cancel : (255 * 255) / 255 = 255 := Nat.mul_div_cancel 255 (by decide)
  rw [h_cancel] at h_div
  exact h_div

/-- Theorem: Opaque Blending Preserves Source.
    When alpha is 255 (fully opaque), blendChannel s d 255 evaluates exactly to s. -/
theorem blend_channel_opaque (s d : Nat) :
    blendChannel s d 255 = s := by
  dsimp [blendChannel]
  exact Nat.mul_div_cancel s (by decide)

/-- Theorem: Transparent Blending Preserves Destination.
    When alpha is 0 (fully transparent), blendChannel s d 0 evaluates exactly to d. -/
theorem blend_channel_transparent (s d : Nat) :
    blendChannel s d 0 = d := by
  dsimp [blendChannel]
  rw [Nat.zero_add]
  exact Nat.mul_div_cancel d (by decide)

/-- Decoded Sprite Invariant:
    A bitmap of dimensions w * h has exactly w * h total pixels. -/
def spritePixelCount (w h : Nat) : Nat :=
  w * h

/-- Anchor origin translation roundtrip:
    Subtracting anchor origin and adding it back recovers the world position. -/
theorem anchor_origin_roundtrip (world_pos origin : Nat) :
    (world_pos + origin) - origin = world_pos := by
  exact Nat.add_sub_cancel world_pos origin

end Transport
