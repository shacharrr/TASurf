// Rendering a run to video with SVR (Source Video Render), for "render" requests from the desktop app.
//
// The app starts the game through SVR's launcher, which hooks startmovie and endmovie. A render is an ordinary
// run at normal speed on the replay bot, seen through its eyes: you're moved to the spectators and watch it in
// first person (the engine's own view: smooth, it shows the replay pitch, and SVR's velocity overlay follows the
// player you watch). Beams (the path drawings) and the weapon are hidden, the movie starts on tick 0 and ends
// tail seconds after the last tick, then you're put back on your team where you were (edit mode's respawn does
// that) and the view settings SVR changed for the movie are put back.
//
// startmovie reaches your game through ClientCommand (CS:S lets the server run it on its own host). Without SVR the
// engine's own startmovie would write image files instead, so the app only sends render requests to a game with
// SVR loaded.
//
// The request (remote.sp) has, besides id and load:
//   render <file>      the movie's file name in SVR's data/movies (name.mp4, name.mov or name.mkv)
//   tail <seconds>     video after the last tick (default 0.5)
//   viewmodel 0|1      show the weapon (default 0)
//   path <csv>         draw the path still ahead, from this run CSV (0.18; default none)
//
// The path in the video is not draw.sp's, which sends the same beams again and again and would flicker: each piece is
// sent once, a while before the player gets there, and lives exactly until then. So it's always the path ahead, up to
// the next teleport. Walls hide it, as the game draws it.

// The render's state and what the request asked for are declared in types.sp (remote.sp reads requests first).

#define RENDER_PIECE 4      // ticks in one beam
#define RENDER_AHEAD 10.0   // seconds of path in view (a beam lives at most 25.6)
#define RENDER_JUMP 131.0   // units in a tick no speed reaches: a teleport

ArrayList g_RenderPoints;  // the path (draw.sp's points); null: none
int g_RenderFirst;         // the tick of its first point
int g_RenderNext;          // the point the next beam starts at

// The request's path, loaded. False: it can't be (why is in error).
bool Render_LoadPath(char[] error, int errlen)
{
	delete g_RenderPoints;
	if (g_ReqRenderPath[0] == '\0')
	{
		return true;
	}
	if (!IsValidName(g_ReqRenderPath))
	{
		strcopy(error, errlen, "bad path file name");
		return false;
	}
	char path[PLATFORM_MAX_PATH];
	BuildPath(Path_SM, path, sizeof(path), "%s/runs/%s", TAS_DATA_DIR, g_ReqRenderPath);
	g_RenderPoints = new ArrayList(DRAW_POINT);
	if (!Draw_LoadCsv(path, g_RenderPoints, g_RenderFirst, error, errlen))
	{
		delete g_RenderPoints;
		return false;
	}
	g_RenderNext = 0;
	return true;
}

// Send the pieces that come into view at tick (OnPlayerRunCmdPost, before the run: tick 0).
void Render_DrawPath(int host, int tick)
{
	if (g_RenderPoints == null)
	{
		return;
	}
	int n = g_RenderPoints.Length, now = tick - g_RenderFirst;
	int ahead = now + RoundToNearest(RENDER_AHEAD / GetTickInterval());
	if (g_RenderNext < now)
	{
		g_RenderNext = now;
	}
	int budget = g_cvDrawBudget.IntValue;
	float p[DRAW_POINT], q[DRAW_POINT], r[DRAW_POINT], a[3], b[3];
	int color[4];
	SetColor(color, 255, 154, 42);
	for (int sent = 0; sent < budget && g_RenderNext < n - 1 && g_RenderNext < ahead; sent++)
	{
		int from = g_RenderNext, to = from;
		g_RenderPoints.GetArray(from, p, sizeof(p));
		q = p;
		bool teleport = false;
		while (to < n - 1 && to < from + RENDER_PIECE)
		{
			g_RenderPoints.GetArray(to + 1, r, sizeof(r));
			float dx = r[0] - q[0], dy = r[1] - q[1], dz = r[2] - q[2];
			if (SquareRoot(dx * dx + dy * dy + dz * dz) > RENDER_JUMP)
			{
				teleport = true;
				break;
			}
			q = r;
			to++;
		}
		if (teleport && to == from)
		{
			if (now < from)
			{
				return;  // what's after a teleport shows once the player is there
			}
			g_RenderNext = from + 1;
			continue;
		}
		for (int c = 0; c < 3; c++)
		{
			a[c] = p[c];
			b[c] = q[c];
		}
		a[2] += g_cvDrawZOffset.FloatValue;
		b[2] += g_cvDrawZOffset.FloatValue;
		float life = (to - now) * GetTickInterval();
		TE_SetupBeamPoints(a, b, g_BeamModel, 0, 0, 0, life > 0.1 ? life : 0.1, g_cvBeamWidth.FloatValue, g_cvBeamWidth.FloatValue, 0, 0.0, color, 0);
		TE_SendToClient(host);
		g_RenderNext = to;
	}
}

bool Render_Active()
{
	return g_RenderPhase != Render_None;
}

void Render_ResetRequest()
{
	g_ReqRender = false;
	g_ReqRenderFile[0] = '\0';
	g_ReqRenderTail = 0.5;
	g_ReqRenderViewmodel = false;
	g_ReqRenderPath[0] = '\0';
}

// A movie file name SVR takes: letters, digits, _ - . and one of its containers.
bool Render_ValidFile(const char[] file)
{
	int dot = FindCharInString(file, '.', true);
	if (dot <= 0 || !IsValidName(file))
	{
		return false;
	}
	return StrEqual(file[dot], ".mp4", false) || StrEqual(file[dot], ".mov", false) || StrEqual(file[dot], ".mkv", false);
}

// Instead of Run_Begin for a render request: you to the spectators, then (Timer_RenderGo) the run.
void Render_Begin(int runner, int host)
{
	strcopy(g_RenderFile, sizeof(g_RenderFile), g_ReqRenderFile);
	g_RenderTail = g_ReqRenderTail < 0.0 ? 0.0 : (g_ReqRenderTail > 10.0 ? 10.0 : g_ReqRenderTail);
	g_RenderViewmodel = g_ReqRenderViewmodel;
	g_RenderHost = GetClientUserId(host);
	g_RenderRunner = GetClientUserId(runner);
	g_RenderTeam = GetClientTeam(host);
	g_RenderMovie = false;
	ConVar cheats = FindConVar("sv_cheats");
	g_RenderSetCheats = cheats != null && !cheats.BoolValue;
	if (g_RenderSetCheats)
	{
		cheats.SetInt(1);  // SVR's movie config sets it too; hiding beams and the weapon needs it now
	}
	char error[256];
	if (!Render_LoadPath(error, sizeof(error)))
	{
		TAS_Print(host, "render: no path in the video: %s", error);
	}
	// the path drawings on screen live on until their time is up: hidden, or with a path in the video waited for
	float wait = 0.6;
	if (g_RenderPoints != null && g_Drawing && g_DrawLife + 0.2 > wait)
	{
		wait = g_DrawLife + 0.2;
	}
	Draw_Clear();
	ClientCommand(host, "r_drawbeams %d; r_drawviewmodel %d", g_RenderPoints != null ? 1 : 0, g_RenderViewmodel ? 1 : 0);
	if (g_BeamModel <= 0)
	{
		Draw_Precache();
	}
	ChangeClientTeam(host, CS_TEAM_SPECTATOR);
	g_RenderPhase = Render_PreRoll;
	TAS_Print(host, "render: %s to %s (you watch the replay bot; you're put back afterwards)", g_BakedName, g_RenderFile);
	CreateTimer(wait, Timer_RenderGo, _, TIMER_FLAG_NO_MAPCHANGE);
}

public Action Timer_RenderGo(Handle timer)
{
	if (g_RenderPhase != Render_PreRoll)
	{
		return Plugin_Stop;
	}
	int host = GetClientOfUserId(g_RenderHost), runner = GetClientOfUserId(g_RenderRunner);
	if (host <= 0 || runner <= 0 || !IsPlayerAlive(runner))
	{
		if (g_RequestId[0] != '\0')
		{
			Remote_WriteResult(g_RequestId, "error", "-", host <= 0 ? "you left the game" : "the replay bot isn't there");
			g_RequestId[0] = '\0';
		}
		Render_Restore();
		return Plugin_Stop;
	}
	Render_Watch(host, runner);
	g_RenderPhase = Render_Playing;
	Run_Begin(runner, host);
	return Plugin_Stop;
}

// First person on the runner (again every tick: a click in the game would move the view to another player).
void Render_Watch(int host, int runner)
{
	if (GetEntPropEnt(host, Prop_Send, "m_hObserverTarget") != runner)
	{
		SetEntPropEnt(host, Prop_Send, "m_hObserverTarget", runner);
	}
	if (GetEntProp(host, Prop_Send, "m_iObserverMode") != 4)
	{
		SetEntProp(host, Prop_Send, "m_iObserverMode", 4);  // OBS_MODE_IN_EYE
	}
}

// Every tick of the render's run (OnPlayerRunCmdPost): the view on the runner; at tick 0, the movie starts.
void Render_Tick(int runner, int tick)
{
	if (g_RenderPhase != Render_Playing)
	{
		return;
	}
	int host = GetClientOfUserId(g_RenderHost);
	if (host <= 0)
	{
		return;
	}
	Render_Watch(host, runner);
	Render_DrawPath(host, tick);
	if (tick == 0 && !g_RenderMovie)
	{
		// timeout: SVR stops by itself should endmovie never come (the game hung, the plugin was reloaded)
		int timeout = RoundToCeil(g_Inputs.Length * GetTickInterval() + g_RenderTail + 5.0);
		ClientCommand(host, "startmovie %s profile=tasurf timeout=%d", g_RenderFile, timeout);
		g_RenderMovie = true;
	}
}

// The render's run ended (Run_Finish): the tail, then endmovie.
void Render_RunEnded()
{
	if (g_RenderPhase != Render_Playing)
	{
		return;
	}
	g_RenderPhase = Render_Tail;
	CreateTimer(g_RenderTail > 0.05 ? g_RenderTail : 0.05, Timer_RenderStop, _, TIMER_FLAG_NO_MAPCHANGE);
}

public Action Timer_RenderStop(Handle timer)
{
	int host = GetClientOfUserId(g_RenderHost);
	if (host > 0 && g_RenderMovie)
	{
		ClientCommand(host, "endmovie");
	}
	CreateTimer(1.0, Timer_RenderRestore, _, TIMER_FLAG_NO_MAPCHANGE);
	return Plugin_Stop;
}

public Action Timer_RenderRestore(Handle timer)
{
	Render_Restore();
	return Plugin_Stop;
}

// You back on your team (edit mode's respawn puts you where you were), the view as it was before the movie:
// SVR's movie config turns off the HUD, prediction and interpolation and makes the game sleep when it's in the
// background, and doesn't turn them back.
void Render_Restore()
{
	int host = GetClientOfUserId(g_RenderHost);
	if (host > 0 && IsClientInGame(host))
	{
		ClientCommand(host, "r_drawbeams 1; r_drawviewmodel 1; cl_drawhud 1; cl_predict 1; cl_interp 0.1; cl_interp_ratio 2; engine_no_focus_sleep 0");
		if (GetClientTeam(host) != g_RenderTeam && g_RenderTeam >= CS_TEAM_T)
		{
			ChangeClientTeam(host, g_RenderTeam);
			CS_RespawnPlayer(host);
		}
	}
	if (g_RenderSetCheats)
	{
		// after your game has run the commands above: some need cheats on (turning them off resets those anyway)
		CreateTimer(1.0, Timer_RenderCheatsOff, _, TIMER_FLAG_NO_MAPCHANGE);
		g_RenderSetCheats = false;
	}
	g_RenderPhase = Render_None;
	g_RenderMovie = false;
	delete g_RenderPoints;
	Remote_ResetDraw();  // the editor's drawing comes back
}

public Action Timer_RenderCheatsOff(Handle timer)
{
	if (!Render_Active() && g_RunState == Run_Idle && !g_Preview)  // a preview since sets and puts back cheats itself
	{
		ConVar cheats = FindConVar("sv_cheats");
		if (cheats != null)
		{
			cheats.SetInt(0);
		}
	}
	return Plugin_Stop;
}

// The map is ending: nothing of the render survives it.
void Render_OnMapEnd()
{
	if (Render_Active())
	{
		g_RenderPhase = Render_None;
		g_RenderMovie = false;
		delete g_RenderPoints;
		if (g_RenderSetCheats)
		{
			ConVar cheats = FindConVar("sv_cheats");
			if (cheats != null)
			{
				cheats.SetInt(0);
			}
			g_RenderSetCheats = false;
		}
	}
}
