"GameInfo"
{
	game 		"sample"
	title 		"Sample"
	type		multiplayer_only

	// A short file with the same structure as Deadlock's gameinfo.gi. It is only for the tests.
	Localize
	{
		SampleOption	1
	}

	FileSystem
	{
		// The entries here use tabs, spaces and Windows line endings, like the real file.
		SearchPaths
		{
			// Language folders come first.
			Game_UILanguage		citadel_*LANGUAGE*

			// Folders that the game mounts only in some modes.
			Game_UILanguage     citadel_*LANGUAGE*
			Game_LowViolence    citadel_lv
			Game                citadel/addons
			Mod                 citadel
			Write               citadel
			Game                citadel
			Write               core
			Mod                 core
			Game                core
		}

		"UserSettingsPathID"		"USRLOCAL"
		"LegacyUserSettingsPathID"	"MOD"
	}

	SampleSection
	{
		"QuotedKey"		"quoted value"	// a comment after a value
		PlainKey 0
		Nested
		{
			// "Game" outside SearchPaths must stay as it is.
			Game	citadel
			"min"	"0"
		}
	}
}
