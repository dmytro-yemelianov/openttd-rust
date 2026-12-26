/* Plays the real OpenTTD and logs "<trace>|<line>". record_game.sh turns the log into tests/oracle/<trace>.tsv. */
class Recorder extends AIController {
	function Start();
}

function Say(trace, line) { AILog.Info(trace + "|" + line); }

/* A free flat straight strip of `length` tiles along the x axis, `width` tiles wide. */
function FindStrip(length, width, water) {
	for (local y = 4; y < AIMap.GetMapSizeY() - 4 - width; y++) {
		local run = 0;
		for (local x = 4; x < AIMap.GetMapSizeX() - 4; x++) {
			local good = true;
			for (local w = 0; w < width && good; w++) {
				local t = AIMap.GetTileIndex(x, y + w);
				good = AITile.GetSlope(t) == AITile.SLOPE_FLAT && (water ? AITile.IsWaterTile(t) : AITile.IsBuildable(t));
			}
			run = good ? run + 1 : 0;
			if (run == length) return AIMap.GetTileIndex(x - length + 1, y);
		}
	}
	throw "no strip of " + length + " tiles";
}

function Must(ok, what) { if (!ok) throw what + ": " + AIError.GetLastErrorString(); return ok; }

function FindEngine(type, name) {
	local list = AIEngineList(type);
	foreach (e, _ in list) if (AIEngine.GetName(e) == name) return e;
	throw "no engine " + name;
}

/* Columns: tick, tiles from the start of the strip, speed (km/h-ish). */
function Follow(trace, v, start, ticks) {
	Must(AIVehicle.StartStopVehicle(v), "start");
	local t0 = AIController.GetTick();
	for (local i = 0; i < ticks; i++) {
		local at = AIVehicle.GetLocation(v);
		Say(trace, (AIController.GetTick() - t0) + " " + (AIMap.GetTileX(at) - AIMap.GetTileX(start)) + " " + AIVehicle.GetCurrentSpeed(v));
		AIController.Sleep(1);
	}
}

function Recorder::Prices() {
	foreach (type in [AIVehicle.VT_RAIL, AIVehicle.VT_ROAD, AIVehicle.VT_WATER, AIVehicle.VT_AIR]) {
		local list = AIEngineList(type);
		list.Sort(AIList.SORT_BY_ITEM, true);
		foreach (e, _ in list) {
			if (!AIEngine.IsValidEngine(e)) continue;
			Say("engine_prices", e + " " + type + " " + AIEngine.GetPrice(e) + " " + AIEngine.GetRunningCost(e) + " " + AIEngine.GetMaxSpeed(e)
				+ " " + AIEngine.GetCapacity(e) + " " + AIEngine.GetPower(e) + " " + AIEngine.GetWeight(e) + " " + AIEngine.GetMaxTractiveEffort(e) + " " + AIEngine.GetName(e));
		}
	}
	foreach (t, _ in AIRailTypeList()) {
		Say("build_prices", "rail_type_" + t + " " + AIRail.GetBuildCost(t, AIRail.BT_TRACK));
		Say("build_prices", "rail_factor_" + t + " " + AIRail.GetMaintenanceCostFactor(t));
	}
	Say("build_prices", "road_factor " + AIRoad.GetMaintenanceCostFactor(AIRoad.ROADTYPE_ROAD));
	foreach (name, t in { small = AIAirport.AT_SMALL, large = AIAirport.AT_LARGE, metropolitan = AIAirport.AT_METROPOLITAN, heliport = AIAirport.AT_HELIPORT }) {
		if (AIAirport.GetPrice(t) >= 0) Say("build_prices", "airport_" + name + " " + AIAirport.GetPrice(t)); // -1: not sold this year
		Say("build_prices", "airport_upkeep_" + name + " " + AIAirport.GetMonthlyMaintenanceCost(t));
	}
	/* Columns: id, length with both ramps, price without the track, name. */
	for (local b = 0; b < 13; b++) {
		if (!AIBridge.IsValidBridge(b)) continue;
		foreach (n in [2, 3, 4, 5, 6, 8, 10, 14, 16]) Say("bridge_prices", b + " " + n + " " + AIBridge.GetPrice(b, n) + " " + AIBridge.GetName(b, AIVehicle.VT_ROAD));
	}
	if (AIDate.GetYear(AIDate.GetCurrentDate()) > 1950) return;
	Say("build_prices", "rail " + AIRail.GetBuildCost(0, AIRail.BT_TRACK));
	Say("build_prices", "road " + AIRoad.GetBuildCost(AIRoad.ROADTYPE_ROAD, AIRoad.BT_ROAD));
	Say("build_prices", "bus_stop " + AIRoad.GetBuildCost(AIRoad.ROADTYPE_ROAD, AIRoad.BT_BUS_STOP));
	Say("build_prices", "road_depot " + AIRoad.GetBuildCost(AIRoad.ROADTYPE_ROAD, AIRoad.BT_DEPOT));
	Say("build_prices", "rail_station " + AIRail.GetBuildCost(0, AIRail.BT_STATION));
	Say("build_prices", "dock " + AIMarine.GetBuildCost(AIMarine.BT_DOCK));
	Say("build_prices", "ship_depot " + AIMarine.GetBuildCost(AIMarine.BT_DEPOT));
	Say("build_prices", "truck_stop " + AIRoad.GetBuildCost(AIRoad.ROADTYPE_ROAD, AIRoad.BT_TRUCK_STOP));
	Say("build_prices", "signal " + AIRail.GetBuildCost(0, AIRail.BT_SIGNAL));
	Say("build_prices", "small_airport " + AIAirport.GetPrice(AIAirport.AT_SMALL));
}

function Recorder::Road() {
	local n = 24, s = FindStrip(n, 1, false), at = function(i):(s) { return s + i; };
	AIRoad.SetCurrentRoadType(AIRoad.ROADTYPE_ROAD);
	Must(AIRoad.BuildRoad(at(1), at(n - 1)), "road");
	Must(AIRoad.BuildRoadDepot(at(0), at(1)), "road depot");
	Must(AIRoad.BuildRoad(at(0), at(1)), "depot road");
	Must(AIRoad.BuildDriveThroughRoadStation(at(n - 2), at(n - 3), AIRoad.ROADVEHTYPE_BUS, AIStation.STATION_NEW), "stop");
	local v = AIVehicle.BuildVehicle(at(0), FindEngine(AIVehicle.VT_ROAD, "MPS Regal Bus"));
	Must(AIVehicle.IsValidVehicle(v), "bus");
	Must(AIOrder.AppendOrder(v, at(n - 2), AIOrder.OF_NONE), "order");
	Follow("road_run", v, s, 1000);
}

function Recorder::Rail() {
	local n = 34, s = FindStrip(n, 1, false), at = function(i):(s) { return s + i; };
	AIRail.SetCurrentRailType(0);
	Must(AIRail.BuildRailDepot(at(0), at(1)), "rail depot");
	Must(AIRail.BuildRail(at(0), at(1), at(n - 4)), "rail");
	Must(AIRail.BuildRailStation(at(n - 4), AIRail.RAILTRACK_NE_SW, 1, 3, AIStation.STATION_NEW), "rail station");
	local v = AIVehicle.BuildVehicle(at(0), FindEngine(AIVehicle.VT_RAIL, "Kirby Paul Tank (Steam)"));
	Must(AIVehicle.IsValidVehicle(v), "engine");
	local wagon = FindEngine(AIVehicle.VT_RAIL, "Passenger Carriage");
	for (local i = 0; i < 2; i++) {
		local w = AIVehicle.BuildVehicle(at(0), wagon);
		Must(AIVehicle.IsValidVehicle(w), "wagon");
		if (AIVehicle.GetVehicleType(w) != AIVehicle.VT_INVALID) AIVehicle.MoveWagon(w, 0, v, AIVehicle.GetNumWagons(v) - 1);
	}
	Say("rail_run", "# Kirby Paul Tank with " + (AIVehicle.GetNumWagons(v) - 1) + " passenger carriages");
	Must(AIOrder.AppendOrder(v, at(n - 4), AIOrder.OF_NONE), "order");
	Follow("rail_run", v, s, 1200);
}

function Recorder::Water() {
	local n = 24, s = FindStrip(n, 1, true), at = function(i):(s) { return s + i; };
	Must(AIMarine.BuildWaterDepot(at(0), at(1)), "ship depot");
	Must(AIMarine.BuildBuoy(at(n - 1)), "buoy");
	local v = AIVehicle.BuildVehicle(at(0), FindEngine(AIVehicle.VT_WATER, "MPS Passenger Ferry"));
	Must(AIVehicle.IsValidVehicle(v), "ship");
	Must(AIOrder.AppendOrder(v, at(n - 1), AIOrder.OF_NONE), "order");
	Follow("ship_run", v, s, 1500);
}

/* Columns: what, pieces the company owns, monthly upkeep. */
function Upkeep(what, kind) {
	Say("upkeep", what + " " + AIInfrastructure.GetInfrastructurePieceCount(AICompany.COMPANY_SELF, kind) + " " + AIInfrastructure.GetMonthlyInfrastructureCosts(AICompany.COMPANY_SELF, kind));
}

function Recorder::Network() {
	local n = 24, s = FindStrip(n, 1, false), at = function(i):(s) { return s + i; };
	Upkeep("rail", AIInfrastructure.INFRASTRUCTURE_RAIL);
	for (local i = 1; i < n - 1; i++) {
		Must(AIRail.BuildRail(at(i - 1), at(i), at(i + 1)), "rail piece");
		Upkeep("rail", AIInfrastructure.INFRASTRUCTURE_RAIL);
	}
	for (local i = 2; i < n - 2; i += 2) {
		Must(AIRail.BuildSignal(at(i), at(i + 1), i % 4 == 0 ? AIRail.SIGNALTYPE_PBS : AIRail.SIGNALTYPE_NORMAL_TWOWAY), "signal");
		Upkeep(i % 4 == 0 ? "signal" : "signal_twoway", AIInfrastructure.INFRASTRUCTURE_SIGNALS);
	}
	s = FindStrip(n, 1, false);
	Upkeep("road", AIInfrastructure.INFRASTRUCTURE_ROAD);
	for (local i = 1; i < n; i++) {
		Must(AIRoad.BuildRoad(s + i - 1, s + i), "road piece");
		Upkeep("road", AIInfrastructure.INFRASTRUCTURE_ROAD);
	}
	Upkeep("station", AIInfrastructure.INFRASTRUCTURE_STATION);
	for (local i = 2; i < n - 2; i += 3) {
		Must(AIRoad.BuildDriveThroughRoadStation(s + i, s + i + 1, AIRoad.ROADVEHTYPE_BUS, AIStation.STATION_NEW), "stop");
		Upkeep("station", AIInfrastructure.INFRASTRUCTURE_STATION);
	}
	s = FindStrip(7, 1, false);
	Upkeep("before_road_bridge", AIInfrastructure.INFRASTRUCTURE_ROAD);
	Must(AIBridge.BuildBridge(AIVehicle.VT_ROAD, 0, s + 1, s + 5), "bridge");
	Upkeep("road_bridge_5", AIInfrastructure.INFRASTRUCTURE_ROAD);
}

/* A plane flies straight along the x axis, against it: both runways are in one line. Columns as in Follow. */
function Recorder::Air() {
	local free = function(x, y) {
		for (local dx = 0; dx < 4; dx++) for (local dy = 0; dy < 3; dy++) {
			local t = AIMap.GetTileIndex(x + dx, y + dy);
			if (AITile.GetSlope(t) != AITile.SLOPE_FLAT || !AITile.IsBuildable(t)) return false;
		}
		return true;
	};
	local from = null, to = null;
	for (local y = 4; y < AIMap.GetMapSizeY() - 8 && from == null; y++) {
		local first = -1, last = -1;
		for (local x = 4; x < AIMap.GetMapSizeX() - 8; x++) if (free(x, y)) { if (first < 0) first = x; last = x; }
		if (first >= 0 && last - first >= 60) { to = AIMap.GetTileIndex(first, y); from = AIMap.GetTileIndex(last, y); }
	}
	Must(from != null, "two airport sites");
	Must(AIAirport.BuildAirport(from, AIAirport.AT_SMALL, AIStation.STATION_NEW), "first airport");
	Must(AIAirport.BuildAirport(to, AIAirport.AT_SMALL, AIStation.STATION_NEW), "second airport");
	local v = AIVehicle.BuildVehicle(AIAirport.GetHangarOfAirport(from), FindEngine(AIVehicle.VT_AIR, "Sampson U52"));
	Must(AIVehicle.IsValidVehicle(v), "plane");
	Must(AIOrder.AppendOrder(v, to, AIOrder.OF_NONE), "order");
	Say("air_run", "# Sampson U52, from the small airport at 0 to the one at " + (AIMap.GetTileX(to) - AIMap.GetTileX(from)));
	Follow("air_run", v, from, 2500);
}

/* Columns: age in days, price when new, value. */
function Recorder::Values() {
	local seen = {};
	for (local i = 0; i < 2000; i++) {
		foreach (v, _ in AIVehicleList()) {
			local value = AIVehicle.GetCurrentValue(v);
			if (AIVehicle.GetVehicleType(v) == AIVehicle.VT_RAIL || (v in seen && seen[v] == value)) continue; // a train is worth its wagons too
			seen[v] <- value;
			Say("vehicle_value", AIVehicle.GetAge(v) + " " + AIEngine.GetPrice(AIVehicle.GetEngineType(v)) + " " + value);
		}
		this.Sleep(1);
	}
}

/* What a command would cost, without the clearing of its two end tiles. */
function Recorder::Tunnels() {
	local seen = {};
	for (local t = 1; t < AIMap.GetMapSize(); t++) {
		local end = AIMap.IsValidTile(t) ? AITunnel.GetOtherTunnelEnd(t) : AIMap.TILE_INVALID;
		if (!AIMap.IsValidTile(end) || end <= t || AITile.GetComplementSlope(AITile.GetSlope(t)) != AITile.GetSlope(end)) continue;
		local length = AIMap.DistanceManhattan(t, end) + 1;
		if (length in seen) continue;
		local test = AITestMode(), bill = AIAccounting();
		if (!AITile.DemolishTile(t) || !AITile.DemolishTile(end)) continue;
		local clear = bill.GetCosts();
		bill.ResetCosts();
		if (!AITunnel.BuildTunnel(AIVehicle.VT_RAIL, t)) continue;
		seen[length] <- true;
		Say("tunnel_prices", length + " " + (bill.GetCosts() - clear));
	}
}

function Recorder::Start() {
	AICompany.SetLoanAmount(AICompany.GetMaxLoanAmount());
	this.Prices();
	if (AIDate.GetYear(AIDate.GetCurrentDate()) > 1950) { Say("done", ""); return; } // a later start only adds engines
	/* Direct calls: the game cannot suspend a script inside part.call(). */
	try { this.Road(); } catch (e) { Say("error", "road: " + e); }
	try { this.Rail(); } catch (e) { Say("error", "rail: " + e); }
	try { this.Tunnels(); } catch (e) { Say("error", "tunnels: " + e); }
	try { this.Network(); } catch (e) { Say("error", "network: " + e); }
	try { this.Water(); } catch (e) { Say("error", "water: " + e); }
	try { this.Air(); } catch (e) { Say("error", "air: " + e); }
	try { this.Values(); } catch (e) { Say("error", "values: " + e); }
	Say("done", "");
	while (true) this.Sleep(1000);
}
