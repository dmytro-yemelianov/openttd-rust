namespace Transport

/-!
  # Formal Verification of Road Network Topology and Connection Reciprocity
  Mirrors `crates/transport-types/src/road.rs` and `crates/transport-world/src/map.rs`.
-/

/-- The four edge borders of a tile for road connections. -/
inductive RoadBorder where
  | NW : RoadBorder
  | SW : RoadBorder
  | SE : RoadBorder
  | NE : RoadBorder
  deriving DecidableEq, Repr

/-- Inversion / opposite border facing across a tile boundary. -/
def RoadBorder.opposite : RoadBorder → RoadBorder
  | NW => SE
  | SW => NE
  | SE => NW
  | NE => SW

/-- Theorem: Border opposition is an involution (self-inverse). -/
@[simp]
theorem road_border_opposite_involutive (b : RoadBorder) :
    b.opposite.opposite = b := by
  cases b <;> rfl

/-- 4-bit representation of road connectivity on a tile. -/
structure RoadBits where
  nw : Bool
  sw : Bool
  se : Bool
  ne : Bool
  deriving DecidableEq, Repr

/-- Query whether a road border is active on this tile. -/
def RoadBits.hasBorder (r : RoadBits) : RoadBorder → Bool
  | RoadBorder.NW => r.nw
  | RoadBorder.SW => r.sw
  | RoadBorder.SE => r.se
  | RoadBorder.NE => r.ne

/-- Bitwise union of two road tile configurations. -/
def RoadBits.union (a b : RoadBits) : RoadBits :=
  ⟨a.nw || b.nw, a.sw || b.sw, a.se || b.se, a.ne || b.ne⟩

/-- Bitwise difference of two road tile configurations. -/
def RoadBits.difference (a b : RoadBits) : RoadBits :=
  ⟨a.nw && !b.nw, a.sw && !b.sw, a.se && !b.se, a.ne && !b.ne⟩

/-- Bidirectional connection predicate: tile A exiting along border `b` connects
    to tile B if and only if tile A has border `b` and tile B has the reciprocal border. -/
def RoadBits.connects (tileA : RoadBits) (exit : RoadBorder) (tileB : RoadBits) : Bool :=
  tileA.hasBorder exit && tileB.hasBorder exit.opposite

/-- Theorem: Road connection reciprocity.
    Tile A connects to Tile B through border `exit` if and only if
    Tile B connects to Tile A through border `exit.opposite`. -/
theorem road_connection_reciprocal (tileA tileB : RoadBits) (exit : RoadBorder) :
    tileA.connects exit tileB = tileB.connects exit.opposite tileA := by
  dsimp [RoadBits.connects]
  rw [road_border_opposite_involutive]
  exact Bool.and_comm (tileA.hasBorder exit) (tileB.hasBorder exit.opposite)

/-- Theorem: Road union distributes over border membership. -/
theorem road_union_has_border (a b : RoadBits) (dir : RoadBorder) :
    (a.union b).hasBorder dir = (a.hasBorder dir || b.hasBorder dir) := by
  cases dir <;> rfl

/-- Theorem: Road union is commutative. -/
theorem road_union_comm (a b : RoadBits) :
    a.union b = b.union a := by
  dsimp [RoadBits.union]
  rw [Bool.or_comm a.nw b.nw, Bool.or_comm a.sw b.sw, Bool.or_comm a.se b.se, Bool.or_comm a.ne b.ne]

end Transport
