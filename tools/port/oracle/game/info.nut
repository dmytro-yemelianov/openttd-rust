class Recorder extends AIInfo {
	function GetAuthor()      { return "openttd-rust"; }
	function GetName()        { return "Recorder"; }
	function GetShortName()   { return "RCRD"; }
	function GetDescription() { return "Writes what the game does, tick by tick, to the script log."; }
	function GetVersion()     { return 1; }
	function GetAPIVersion()  { return "16"; }
	function GetDate()        { return "2026-12-26"; }
	function CreateInstance() { return "Recorder"; }
	function UseAsRandomAI()  { return false; }
}

RegisterAI(Recorder());
