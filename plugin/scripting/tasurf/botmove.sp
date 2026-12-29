// The replay bot moves like a player.
//
// CS:S's movement treats bots differently in two places, both decided by CBasePlayer::IsBot(), which is always true
// for a CS:S bot (docs/research/replay-bot.md):
//   CCSGameMovement::CheckJumpButton  a bot that jumps without duck held is ducked at once until it lands
//   CCSGameMovement::PlayerSolidMask  a bot also collides with CONTENTS_MONSTERCLIP brushes
// While the plugin is loaded, one byte of each makes the game take the player's way. Only 64-bit CS:S for Windows is
// known. Where the code isn't what's expected (another build), nothing is changed and tas_status says so.

#define BOTMOVE_GAMEDATA "tasurf_botmove"

enum struct BytePatch
{
	char name[16];
	int offset;       // of the byte, from the signature's start
	int bot;          // the game's own byte
	int player;       // the byte that takes the player's way
	Address at;       // where it is, once found
}

BytePatch g_BotMove[2];
bool g_BotMovesAsPlayer;

void BotMove_Init()
{
	g_BotMove[0].name = "BotJump";      // je (not a bot: skip the crouch jump) -> jmp
	g_BotMove[0].offset = 11;
	g_BotMove[0].bot = 0x74;
	g_BotMove[0].player = 0xEB;
	g_BotMove[1].name = "BotSolidMask"; // mov cl, 1 (is a bot) -> mov cl, 0
	g_BotMove[1].offset = 9;
	g_BotMove[1].bot = 0x01;
	g_BotMove[1].player = 0x00;

	g_BotMovesAsPlayer = BotMove_WriteGameData() && BotMove_TryFind();
	if (!g_BotMovesAsPlayer)
	{
		LogError("The replay bot can't be made to move like a player on this build of CS:S: its jumps differ from yours.");
		return;
	}
	for (int i = 0; i < sizeof(g_BotMove); i++)
	{
		StoreToAddress(g_BotMove[i].at, g_BotMove[i].player, NumberType_Int8);
	}
}

void BotMove_Restore()
{
	if (!g_BotMovesAsPlayer)
	{
		return;
	}
	for (int i = 0; i < sizeof(g_BotMove); i++)
	{
		StoreToAddress(g_BotMove[i].at, g_BotMove[i].bot, NumberType_Int8);
	}
	g_BotMovesAsPlayer = false;
}

// BotMove_Find, where a gamedata file SourceMod refuses is an error in its log and "not found", not a plugin that
// doesn't load: an error inside a call started like this ends only that call.
bool BotMove_TryFind()
{
	bool found;
	Call_StartFunction(null, BotMove_Find);
	return Call_Finish(found) == SP_ERROR_NONE && found;
}

// Both places, or neither: true when each holds a byte this file knows.
bool BotMove_Find()
{
	GameData data = new GameData(BOTMOVE_GAMEDATA);
	bool found = true;
	for (int i = 0; i < sizeof(g_BotMove) && found; i++)
	{
		Address start = data.GetAddress(g_BotMove[i].name);
		if (start == Address_Null)
		{
			found = false;
			break;
		}
		g_BotMove[i].at = start + view_as<Address>(g_BotMove[i].offset);
		int now = LoadFromAddress(g_BotMove[i].at, NumberType_Int8) & 0xFF;
		found = now == g_BotMove[i].bot || now == g_BotMove[i].player;
	}
	delete data;
	return found;
}

// SourceMod finds code by signatures in a gamedata file. The plugin writes its own, so it stays a single file to install.
// SourceMod reads one name, one brace or one "key" "value" pair per line, and refuses the file otherwise.
bool BotMove_WriteGameData()
{
	char path[PLATFORM_MAX_PATH];
	BuildPath(Path_SM, path, sizeof(path), "gamedata/%s.txt", BOTMOVE_GAMEDATA);
	File f = OpenFile(path, "w");
	if (f == null)
	{
		return false;
	}
	f.WriteLine("// Written by TASurf (botmove.sp) every time it loads.");
	f.WriteLine("\"Games\"");
	f.WriteLine("{");
	f.WriteLine("\"cstrike\"");
	f.WriteLine("{");
	f.WriteLine("\"Addresses\"");
	f.WriteLine("{");
	for (int i = 0; i < sizeof(g_BotMove); i++)
	{
		f.WriteLine("\"%s\"", g_BotMove[i].name);
		f.WriteLine("{");
		f.WriteLine("\"signature\" \"%s\"", g_BotMove[i].name);
		f.WriteLine("}");
	}
	f.WriteLine("}");
	f.WriteLine("\"Signatures\"");
	f.WriteLine("{");
	// mov rax,[rcx]; call [rax+IsBot]; test al,al; je +26; mov rax,[rsi]; mov rdi,rbp; test byte [rax+24h],IN_DUCK; jne +1A
	BotMove_WriteSignature(f, g_BotMove[0].name, "48 8B 01 FF 90 2A 2A 2A 2A 84 C0 2A 26 48 8B 06 48 8B FD F6 40 24 04 75 1A");
	// test al,al; jne +4; xor cl,cl; jmp +2; mov cl,1; test bl,bl; je +15; test cl,cl; mov eax,MASK_PLAYERSOLID_BRUSHONLY
	BotMove_WriteSignature(f, g_BotMove[1].name, "84 C0 75 04 32 C9 EB 02 B1 2A 84 DB 74 15 84 C9 B8 0B 40 01 00");
	f.WriteLine("}");
	f.WriteLine("}");
	f.WriteLine("}");
	delete f;
	return true;
}

// bytes: two hex digits each, separated by spaces; 2A matches any byte.
void BotMove_WriteSignature(File f, const char[] name, const char[] bytes)
{
	char escaped[256];
	int n;
	for (int i = 0; bytes[i] != '\0'; i += bytes[i + 2] == '\0' ? 2 : 3)
	{
		n += FormatEx(escaped[n], sizeof(escaped) - n, "\\x%c%c", bytes[i], bytes[i + 1]);
	}
	f.WriteLine("\"%s\"", name);
	f.WriteLine("{");
	f.WriteLine("\"library\" \"server\"");
	f.WriteLine("\"windows64\" \"%s\"", escaped);
	f.WriteLine("}");
}
