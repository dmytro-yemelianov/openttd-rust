/*
 * SPDX-License-Identifier: GPL-2.0-only
 *
 * Calls the real OpenTTD functions and prints what they answer. It is linked against OpenTTD's own object files
 * (tools/port/oracle/record.sh), so nothing here repeats upstream logic. It is a developer tool: no crate, no
 * release and no CI step builds it. Only the numbers it prints are stored in this repository.
 *
 * Usage: driver <trace name>. Each line is: inputs, "=>", outputs, separated by tabs.
 */
#include "stdafx.h"
#include "cargotype.h"
#include "core/math_func.hpp"
#include "core/random_func.hpp"
#include "economy_func.h"
#include "landscape.h"
#include "settings_type.h"
#include "slope_func.h"

#include <cstdio>
#include <cstring>

static void Random()
{
	for (uint32_t seed : {0U, 1U, 42U, 0xDEADBEEFU, 0xFFFFFFFFU}) {
		Randomizer r;
		r.SetSeed(seed);
		for (int i = 0; i < 16; i++) printf("%u\t%d\t=>\t%u\n", seed, i, r.Next());
	}
}

static void ApplyFoundation()
{
	for (Foundation f : {Foundation::None, Foundation::Leveled, Foundation::InclinedX, Foundation::InclinedY}) {
		for (int s = 0; s < 31; s++) {
			Slope in = static_cast<Slope>(s);
			/* 15 and the steep values without exactly three raised corners are not slopes. */
			if (s == 15 || (IsSteepSlope(in) && s != SLOPE_STEEP_W && s != SLOPE_STEEP_S && s != SLOPE_STEEP_E && s != SLOPE_STEEP_N)) continue;
			/* A flat tile has no foundation (the @pre of ApplyFoundationToSlope: a valid combination). */
			if (f != Foundation::None && in == SLOPE_FLAT) continue;
			/* An inclined foundation exists only where one corner is the highest. */
			bool inclined = f == Foundation::InclinedX || f == Foundation::InclinedY;
			if (inclined && !IsSteepSlope(in) && !IsSlopeWithOneCornerRaised(in)) continue;
			Slope out = in;
			uint dz = ApplyFoundationToSlope(f, out);
			printf("%d\t%d\t=>\t%d\t%u\n", to_underlying(f), s, static_cast<int>(out), dz);
		}
	}
}

/* Rust works at 1:1 zoom, so screen coordinates are given and taken in units of ZOOM_BASE. */
static void Remap()
{
	for (int x = -33; x <= 48; x += 9) {
		for (int y = -33; y <= 48; y += 9) {
			for (int z : {0, 8, 24}) {
				Point p = RemapCoords(x, y, z);
				printf("%d\t%d\t%d\t=>\t%d\t%d\n", x, y, z, p.x / (int)ZOOM_BASE, p.y / (int)ZOOM_BASE);
			}
		}
	}
}

static void InverseRemap()
{
	for (int x = -67; x <= 67; x += 7) {
		for (int y = -35; y <= 35; y += 5) {
			Point p = InverseRemapCoords(x * (int)ZOOM_BASE, y * (int)ZOOM_BASE);
			printf("%d\t%d\t=>\t%d\t%d\n", x, y, p.x, p.y);
		}
	}
}

static void PartialPixelZ()
{
	for (int s : {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 23, 27, 29, 30}) {
		for (int x = 0; x < 16; x += 5) {
			for (int y = 0; y < 16; y += 5) printf("%d\t%d\t%d\t=>\t%u\n", s, x, y, GetPartialPixelZ(x, y, static_cast<Slope>(s)));
		}
	}
}

/* Before inflation: current_payment is the initial payment. Columns: cargo bit, initial payment, two transit periods,
 * pieces, distance, transit periods taken => income. */
static void CargoIncome()
{
	_settings_game.economy.cargo_aging_rate = 100;
	SetupCargoForClimate(LandscapeType::Temperate);
	for (CargoSpec *cs : CargoSpec::Iterate()) {
		cs->current_payment = cs->initial_payment;
		for (uint pieces : {1U, 20U, 100U}) {
			for (uint dist : {1U, 20U, 100U, 400U}) {
				for (uint16_t t : {0, 5, 20, 60, 200, 255, 600}) {
					printf("%d\t%d\t%d\t%d\t%u\t%u\t%u\t=>\t%lld\n", cs->bitnum, cs->initial_payment, cs->transit_periods[0], cs->transit_periods[1],
						pieces, dist, t, static_cast<long long>(static_cast<int64_t>(GetTransportedGoodsIncome(pieces, dist, t, cs->Index()))));
				}
			}
		}
	}
}

int main(int argc, char **argv)
{
	static const struct { const char *name; void (*run)(); } TRACES[] = {
		{"random", Random}, {"apply_foundation", ApplyFoundation}, {"remap_coords", Remap},
		{"inverse_remap_coords", InverseRemap}, {"partial_pixel_z", PartialPixelZ}, {"cargo_income", CargoIncome},
	};
	for (const auto &t : TRACES) {
		if (argc == 2 && strcmp(argv[1], t.name) == 0) { t.run(); return 0; }
	}
	return 2;
}
