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
	if (AIDate.GetYear(AIDate.GetCurrentDate()) > 1950) return;
	Say("build_prices", "rail " + AIRail.GetBuildCost(0, AIRail.BT_TRACK));
	Say("build_prices", "road " + AIRoad.GetBuildCost(AIRoad.ROADTYPE_ROAD, AIRoad.BT_ROAD));
	Say("build_prices", "bus_stop " + AIRoad.GetBuildCost(AIRoad.ROADTYPE_ROAD, AIRoad.BT_BUS_STOP));
	Say("build_prices", "road_depot " + AIRoad.GetBuildCost(AIRoad.ROADTYPE_ROAD, AIRoad.BT_DEPOT));
	Say("build_prices", "rail_station " + AIRail.GetBuildCost(0, AIRail.BT_STATION));
	Say("build_prices", "dock " + AIMarine.GetBuildCost(AIMarine.BT_DOCK));
	Say("build_prices", "ship_depot " + AIMarine.GetBuildCost(AIMarine.BT_DEPOT));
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

function Recorder::Start() {
	AICompany.SetLoanAmount(AICompany.GetMaxLoanAmount());
	this.Prices();
	if (AIDate.GetYear(AIDate.GetCurrentDate()) > 1950) { Say("done", ""); return; } // a later start only adds engines
	/* Direct calls: the game cannot suspend a script inside part.call(). */
	try { this.Road(); } catch (e) { Say("error", "road: " + e); }
	try { this.Rail(); } catch (e) { Say("error", "rail: " + e); }
	try { this.Water(); } catch (e) { Say("error", "water: " + e); }
	Say("done", "");
	while (true) this.Sleep(1000);
}
