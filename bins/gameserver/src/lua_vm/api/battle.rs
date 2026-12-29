use super::*;

use crate::battle::{
    normalize_jx_path, BattleLadderEntry, BATTLE_CLEAR_SKIP_END, BATTLE_CLEAR_SKIP_START,
    MAX_BATTLE_DATA_TYPE, MAX_GLB_VALUE_ID,
};

fn with_battle_world<R>(world_id: i32, f: impl FnOnce(Option<&crate::battle::BattleWorldState>) -> R) -> R {
    LUA_WORLD_SNAPSHOT.with(|cell| {
        let snap = cell.borrow();
        f(snap.battle_worlds.get(&world_id))
    })
}

fn with_battle_world_mut<R>(
    world_id: i32,
    f: impl FnOnce(&mut crate::battle::BattleWorldState) -> R,
) -> R {
    LUA_WORLD_SNAPSHOT.with(|cell| {
        let mut snap = cell.borrow_mut();
        f(snap.battle_worlds.entry(world_id).or_default())
    })
}

// --- `BattleSpace::KBattle` Lua APIs ---

// `BT_SetType2Task(type, task_id)` (`0x081dbeb0` -> `KBattlePlayerData::SetType2TaskID` `0x0815df30`).
lua_cb!(cb_bt_set_type2task, |ctx, lib, l| {
    let data_type = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let task_id = (lib.tointegerx)(l, 2, ptr::null_mut()) as i32;
    let world_id = ctx.cur_mission_world(l);
    with_battle_world_mut(world_id, |bw| bw.set_type2task(data_type, task_id));
    ctx.world_battle_ops.push(BattleOp::SetType2Task {
        world_id,
        data_type,
        task_id,
    });
    0
});

// `BT_GetData(type)` (`0x081dbbc0` -> `KBattlePlayerData::GetDataOnType` `0x0815e800`).
lua_cb!(cb_bt_get_data, |ctx, lib, l| {
    let data_type = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let world_id = ctx.cur_mission_world(l);
    let task_id = with_battle_world(world_id, |bw| {
        bw.map(|b| b.task_id_for_type(data_type)).unwrap_or(0)
    });
    let val = if task_id > 0 {
        ctx.cur_player(l)
            .and_then(|p| p.stats.tasks.get(&task_id).copied())
            .unwrap_or(0)
    } else {
        0
    };
    (lib.pushinteger)(l, val as i64);
    1
});

// `BT_SetData(type, val)` (`0x081dbcd0` -> `KBattle::ChangeDataOnType` `0x0815e760`).
lua_cb!(cb_bt_set_data, |ctx, lib, l| {
    let data_type = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let val = (lib.tointegerx)(l, 2, ptr::null_mut()) as i32;
    let world_id = ctx.cur_mission_world(l);
    let task_id = with_battle_world(world_id, |bw| {
        bw.map(|b| b.task_id_for_type(data_type)).unwrap_or(0)
    });
    if task_id > 0 {
        if let Some(slot) = ctx.cur_slot_mut(l) {
            slot.view.stats.tasks.insert(task_id, val);
        }
    }
    0
});

// `BT_ClearPlayerData()` (`0x081dbe30`): zeroes mapped tasks for types `1..=39`,
// explicitly preserving `40..=49` (`PL_BATTLEID`..`PL_ROUND`).
lua_cb!(cb_bt_clear_player_data, |ctx, _lib, l| {
    let world_id = ctx.cur_mission_world(l);
    let mapping = with_battle_world(world_id, |bw| bw.map(|b| b.type2task));
    if let Some(type2task) = mapping {
        if let Some(slot) = ctx.cur_slot_mut(l) {
            for (data_type, &task_id) in type2task.iter().enumerate().skip(1) {
                if (BATTLE_CLEAR_SKIP_START..=BATTLE_CLEAR_SKIP_END).contains(&data_type) {
                    continue;
                }
                if task_id > 0 {
                    slot.view.stats.tasks.insert(task_id, 0);
                }
            }
        }
    }
    0
});

// `BT_LeaveBattle()` (`0x081db630` -> `KBattle::ClearPlayerBattle` `0x0815e0d0`).
lua_cb!(cb_bt_leave_battle, |ctx, _lib, l| {
    let world_id = ctx.cur_mission_world(l);
    if let Some(name) = ctx.cur_player(l).map(|p| p.name.clone()) {
        if !name.is_empty() {
            with_battle_world_mut(world_id, |bw| bw.remove_from_ladder(&name));
            ctx.world_battle_ops.push(BattleOp::LeaveBattle { world_id, name });
        }
    }
    0
});

// `BT_GetGameData(type)` (`0x081db580` -> `KBattleGameData::GetDataOnType` `0x0815df60`).
lua_cb!(cb_bt_get_game_data, |ctx, lib, l| {
    let data_type = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let world_id = ctx.cur_mission_world(l);
    let val = with_battle_world(world_id, |bw| {
        bw.map(|b| b.get_game_data(data_type)).unwrap_or(0)
    });
    (lib.pushinteger)(l, val as i64);
    1
});

// `BT_SetGameData(type, val)` (`0x081dbf60` -> `KBattleGameData::SetDataOnType` `0x0815df80`).
lua_cb!(cb_bt_set_game_data, |ctx, lib, l| {
    let data_type = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let val = (lib.tointegerx)(l, 2, ptr::null_mut()) as i32;
    let world_id = ctx.cur_mission_world(l);
    with_battle_world_mut(world_id, |bw| bw.set_game_data(data_type, val));
    ctx.world_battle_ops.push(BattleOp::SetGameData {
        world_id,
        data_type,
        val,
    });
    0
});

// `BT_SetTypeBonus(type, camp, bonus)` (`0x081daa00`).
lua_cb!(cb_bt_set_type_bonus, |ctx, lib, l| {
    let data_type = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let camp = (lib.tointegerx)(l, 2, ptr::null_mut()) as i32;
    let bonus = (lib.tointegerx)(l, 3, ptr::null_mut()) as i32;
    let world_id = ctx.cur_mission_world(l);
    with_battle_world_mut(world_id, |bw| bw.set_type_bonus(data_type, camp, bonus));
    ctx.world_battle_ops.push(BattleOp::SetTypeBonus {
        world_id,
        data_type,
        camp,
        bonus,
    });
    0
});

// `BT_GetTypeBonus(type, camp)` (`0x081dafe0`).
lua_cb!(cb_bt_get_type_bonus, |ctx, lib, l| {
    let data_type = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let camp = (lib.tointegerx)(l, 2, ptr::null_mut()) as i32;
    let world_id = ctx.cur_mission_world(l);
    let val = with_battle_world(world_id, |bw| {
        bw.map(|b| b.get_type_bonus(data_type, camp)).unwrap_or(0)
    });
    (lib.pushinteger)(l, val as i64);
    1
});

// `BT_GetBattleName()` (`0x081dae80`).
lua_cb!(cb_bt_get_battle_name, |ctx, lib, l| {
    let world_id = ctx.cur_mission_world(l);
    let name = with_battle_world(world_id, |bw| {
        bw.map(|b| b.battle_name.clone()).unwrap_or_default()
    });
    push_str(lib, l, &name);
    1
});

// `BT_SetBattleName(name)` (`0x081db4b0`).
lua_cb!(cb_bt_set_battle_name, |ctx, lib, l| {
    let name = arg_string(lib, l, 1);
    let world_id = ctx.cur_mission_world(l);
    with_battle_world_mut(world_id, |bw| bw.set_battle_name(&name));
    ctx.world_battle_ops.push(BattleOp::SetBattleName { world_id, name });
    0
});

// `BT_SetMissionName(name)` (`0x081db3d0`).
lua_cb!(cb_bt_set_mission_name, |ctx, lib, l| {
    let name = arg_string(lib, l, 1);
    let world_id = ctx.cur_mission_world(l);
    with_battle_world_mut(world_id, |bw| bw.mission_name = name.clone());
    ctx.world_battle_ops.push(BattleOp::SetMissionName { world_id, name });
    0
});

// `BT_SetMissionDesc(desc)` (`0x081db360`).
lua_cb!(cb_bt_set_mission_desc, |ctx, lib, l| {
    let desc = arg_string(lib, l, 1);
    let world_id = ctx.cur_mission_world(l);
    with_battle_world_mut(world_id, |bw| bw.mission_desc = desc.clone());
    ctx.world_battle_ops.push(BattleOp::SetMissionDesc { world_id, desc });
    0
});

// `BT_SetRestTime(sec)` (`0x081dbda0`).
lua_cb!(cb_bt_set_rest_time, |ctx, lib, l| {
    let sec = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let world_id = ctx.cur_mission_world(l);
    with_battle_world_mut(world_id, |bw| bw.rest_time = sec);
    ctx.world_battle_ops.push(BattleOp::SetRestTime { world_id, sec });
    0
});

// `BT_SetView(type)` (`0x081dab00`).
lua_cb!(cb_bt_set_view, |ctx, lib, l| {
    let data_type = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let world_id = ctx.cur_mission_world(l);
    with_battle_world_mut(world_id, |bw| bw.set_view(data_type));
    ctx.world_battle_ops.push(BattleOp::SetView {
        world_id,
        data_type,
    });
    0
});

// `BT_GetBattleParam(idx)` (`0x081dc150`).
lua_cb!(cb_bt_get_battle_param, |ctx, lib, l| {
    let idx = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let world_id = ctx.cur_mission_world(l);
    let val = with_battle_world(world_id, |bw| {
        bw.map(|b| b.battle_param(idx).to_string()).unwrap_or_default()
    });
    push_str(lib, l, &val);
    1
});

// `BT_SortLadder()` (`0x081db940` -> `KBattle::SortLadder` `0x0815eac0`).
lua_cb!(cb_bt_sort_ladder, |ctx, lib, l| {
    let world_id = ctx.cur_mission_world(l);
    let Some(player) = ctx.cur_player(l) else {
        (lib.pushinteger)(l, 0);
        return 1;
    };
    let (name, camp, tasks) = (player.name.clone(), player.stats.cur_camp, player.stats.tasks.clone());
    if name.is_empty() {
        (lib.pushinteger)(l, 0);
        return 1;
    }
    let (rank, entry) = with_battle_world_mut(world_id, |bw| {
        let mut data = [0i32; MAX_BATTLE_DATA_TYPE];
        for t in 1..MAX_BATTLE_DATA_TYPE {
            let tid = bw.type2task[t];
            if tid > 0 && (t == 1 || bw.view_types[t]) {
                data[t] = tasks.get(&tid).copied().unwrap_or(0);
            }
        }
        let entry = BattleLadderEntry {
            name: name.clone(),
            camp,
            data,
        };
        let rank = bw.sort_ladder(entry.clone());
        (rank, entry)
    });
    ctx.world_battle_ops.push(BattleOp::SortLadder { world_id, entry });
    (lib.pushinteger)(l, rank as i64);
    1
});

// `BT_GetTopTenInfo(rank, data_type)` (`0x081daee0`): returns `(name, value)` or nothing (`nil`).
lua_cb!(cb_bt_get_top_ten_info, |ctx, lib, l| {
    if (lib.gettop)(l) < 2 {
        return 0;
    }
    let rank = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let data_type = (lib.tointegerx)(l, 2, ptr::null_mut()) as i32;
    let world_id = ctx.cur_mission_world(l);
    let res = with_battle_world(world_id, |bw| {
        bw.and_then(|b| b.top_ten_info(rank, data_type))
            .map(|(name, val)| (name.to_string(), val))
    });
    let Some((name, val)) = res else {
        return 0;
    };
    push_str(lib, l, &name);
    (lib.pushinteger)(l, val as i64);
    2
});

// `BT_UpdateMemberCount()` (`0x081dabd0`): refreshes per-camp counts from the active mission.
lua_cb!(cb_bt_update_member_count, |ctx, _lib, l| {
    let world_id = ctx.cur_mission_world(l);
    let (c1, c2) = LUA_WORLD_SNAPSHOT.with(|cell| {
        let mut snap = cell.borrow_mut();
        let rule_id = snap
            .battle_worlds
            .get(&world_id)
            .map(|b| b.get_game_data(3).max(0) as u32)
            .unwrap_or(0);
        let ms = if rule_id > 0 {
            snap.missions.get(&(world_id, rule_id))
        } else {
            snap.missions
                .iter()
                .find(|((w, _), _)| *w == world_id)
                .map(|(_, m)| m)
        };
        let (c1, c2) = ms
            .map(|m| {
                let s = m.members.iter().filter(|(_, _, g)| *g == 1).count() as i32;
                let j = m.members.iter().filter(|(_, _, g)| *g == 2).count() as i32;
                (s, j)
            })
            .unwrap_or((0, 0));
        let bw = snap.battle_worlds.entry(world_id).or_default();
        bw.member_counts = [c1 + c2, c1, c2];
        (c1, c2)
    });
    ctx.world_battle_ops.push(BattleOp::UpdateMemberCount {
        world_id,
        camp1: c1,
        camp2: c2,
    });
    0
});

// `BT_ReportResult(win_camp)` (`0x081db210`).
lua_cb!(cb_bt_report_result, |ctx, lib, l| {
    let win_camp = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let world_id = ctx.cur_mission_world(l);
    with_battle_world_mut(world_id, |bw| bw.last_result = win_camp);
    ctx.world_battle_ops.push(BattleOp::ReportResult {
        world_id,
        win_camp,
    });
    0
});

// --- Global integer slots (`GetGlbValue` / `SetGlbValue`) ---

// `GetGlbValue(id)` (`0x08116b70`): valid `0..=5000`.
lua_cb!(cb_get_glb_value, |_ctx, lib, l| {
    let id = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let val = if (0..=MAX_GLB_VALUE_ID).contains(&id) {
        LUA_WORLD_SNAPSHOT.with(|cell| cell.borrow().glb_values.get(&id).copied().unwrap_or(0))
    } else {
        0
    };
    (lib.pushinteger)(l, val as i64);
    1
});

// `SetGlbValue(id, val)` (`0x08116bf0`): valid `0..=5000`.
lua_cb!(cb_set_glb_value, |ctx, lib, l| {
    let id = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let val = (lib.tointegerx)(l, 2, ptr::null_mut()) as i32;
    if (0..=MAX_GLB_VALUE_ID).contains(&id) {
        LUA_WORLD_SNAPSHOT.with(|cell| {
            cell.borrow_mut().glb_values.insert(id, val);
        });
        ctx.world_battle_ops.push(BattleOp::SetGlbValue { id, val });
    }
    0
});

// --- Map info / dynamic traps / clear map / FileName2Id ---

// `GetMapInfoFile(map_id)` (`0x08119ae0`): returns `<id>_MapInfo` from `MapList.ini`.
lua_cb!(cb_get_map_info_file, |ctx, lib, l| {
    if (lib.gettop)(l) != 1 {
        push_str(lib, l, "");
        return 1;
    }
    let map_id = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    if !ctx.loaded_worlds.contains_key(&map_id) {
        push_str(lib, l, "");
        return 1;
    }
    let path = LUA_WORLD_SNAPSHOT
        .with(|cell| cell.borrow().map_info_files.get(&map_id).cloned())
        .or_else(|| crate::battle::load_map_info_files(ctx.root).remove(&map_id))
        .unwrap_or_default();
    push_str(lib, l, &path);
    1
});

// `FileName2Id(path)` (`0x081186c0` -> `g_FileName2Id`).
lua_cb!(cb_filename2id, |_ctx, lib, l| {
    let Some(path) = read_str(lib, l, 1) else {
        (lib.pushinteger)(l, 0);
        return 1;
    };
    let norm = normalize_jx_path(&path);
    let id = jx_pak::file_name_to_id(&jx_data::encode_gbk(&norm));
    (lib.pushinteger)(l, id as i64);
    1
});

// `AddMapTrap(map_id, mps_x, mps_y, script_or_id[, param])` (`0x08119d00`).
lua_cb!(cb_add_map_trap, |ctx, lib, l| {
    if (lib.gettop)(l) < 4 {
        return 0;
    }
    let map_id = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let mps_x = (lib.tointegerx)(l, 2, ptr::null_mut()) as i32;
    let mps_y = (lib.tointegerx)(l, 3, ptr::null_mut()) as i32;
    if !ctx.loaded_worlds.contains_key(&map_id) {
        (lib.pushinteger)(l, 0);
        return 1;
    }
    let (script_id, script_path) = if (lib.lua_type)(l, 4) == LUA_TNUMBER {
        ((lib.tointegerx)(l, 4, ptr::null_mut()) as u32, None)
    } else {
        let raw = read_str(lib, l, 4).unwrap_or_default();
        let norm = normalize_jx_path(&raw);
        let id = jx_pak::file_name_to_id(&jx_data::encode_gbk(&norm));
        (id, Some(norm))
    };
    ctx.world_map_ops.push(MapOp::AddTrap {
        world_id: map_id,
        mps_x,
        mps_y,
        script_id,
        script_path,
    });
    (lib.pushinteger)(l, 1);
    1
});

// `ClearMapTrap(map_id)` (`0x0811a0a0`).
lua_cb!(cb_clear_map_trap, |ctx, lib, l| {
    if (lib.gettop)(l) == 1 {
        let map_id = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
        if ctx.loaded_worlds.contains_key(&map_id) {
            ctx.world_map_ops.push(MapOp::ClearTraps { world_id: map_id });
        }
    }
    0
});

// `ClearMapObj(map_id)` (`0x0811a120`).
lua_cb!(cb_clear_map_obj, |ctx, lib, l| {
    if (lib.gettop)(l) == 1 {
        let map_id = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
        if ctx.loaded_worlds.contains_key(&map_id) {
            ctx.world_map_ops.push(MapOp::ClearObjs { world_id: map_id });
        }
    }
    0
});

// `ClearMapNpc(map_id)` (`0x0811a2f0`).
lua_cb!(cb_clear_map_npc, |ctx, lib, l| {
    if (lib.gettop)(l) >= 1 {
        let map_id = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
        if ctx.loaded_worlds.contains_key(&map_id) {
            ctx.world_map_ops.push(MapOp::ClearNpcs { world_id: map_id });
        }
    }
    0
});

// --- Extended NPC APIs (`AddNpcEx`, `SetNpcDeathScript`, `GetNpcPos`) ---

// `AddNpcEx(template, level, series, subworld, x, y[, no_revive[, name[, is_boss]]])` (`0x0812b900`).
lua_cb!(cb_add_npc_ex, |ctx, lib, l| {
    if (lib.gettop)(l) < 6 {
        (lib.pushinteger)(l, 0);
        return 1;
    }
    let template_id = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let level = (lib.tointegerx)(l, 2, ptr::null_mut()).max(1) as i32;
    let series = (lib.tointegerx)(l, 3, ptr::null_mut()) as i32;
    let world_arg = (lib.tointegerx)(l, 4, ptr::null_mut()) as i32;
    let mps_x = (lib.tointegerx)(l, 5, ptr::null_mut()) as i32;
    let mps_y = (lib.tointegerx)(l, 6, ptr::null_mut()) as i32;
    let no_revive = if (lib.gettop)(l) >= 7 {
        (lib.tointegerx)(l, 7, ptr::null_mut()) != 0
    } else {
        true
    };
    let name = if (lib.gettop)(l) >= 8 {
        arg_string(lib, l, 8)
    } else {
        String::new()
    };
    let is_boss = if (lib.gettop)(l) >= 9 {
        (lib.tointegerx)(l, 9, ptr::null_mut()) as i32
    } else {
        0
    };
    let cur_w = ctx.cur_mission_world(l);
    let world_id = if world_arg > 0 { world_arg } else { cur_w };
    let pending_id = ctx.alloc_pending_npc_id();
    ctx.world_npc_ops.push(NpcOp::Add {
        pending_id,
        template_id,
        level,
        series,
        world_id,
        mps_x,
        mps_y,
        no_revive,
        is_boss,
        name,
    });
    (lib.pushinteger)(l, pending_id as i64);
    1
});

// `SetNpcDeathScript(npc_idx, script_path[, param])` (`0x08118d70`).
lua_cb!(cb_set_npc_death_script, |ctx, lib, l| {
    let npc_id = (lib.tointegerx)(l, 1, ptr::null_mut()).max(0) as u32;
    let script = normalize_jx_path(&arg_string(lib, l, 2));
    if npc_id > 0 {
        ctx.world_npc_ops
            .push(NpcOp::SetDeathScript { npc_id, script });
    }
    0
});

// `GetNpcPos(npc_idx)` (`0x0813ec60`): returns `(mps_x, mps_y, subworld_id)`.
lua_cb!(cb_get_npc_pos, |_ctx, lib, l| {
    let npc_id = (lib.tointegerx)(l, 1, ptr::null_mut()).max(0) as u32;
    let (x, y, w) = LUA_WORLD_SNAPSHOT.with(|cell| {
        cell.borrow()
            .npc_positions
            .get(&npc_id)
            .copied()
            .unwrap_or((0, 0, 0))
    });
    (lib.pushinteger)(l, x as i64);
    (lib.pushinteger)(l, y as i64);
    (lib.pushinteger)(l, w as i64);
    3
});

// --- Player PK / combat / state APIs used by `script/battles/` ---

// `SetPKFlag(flag)` (`0x08122aa0` -> `KPlayerPK::SetNormalPKState(flag, 1)`).
// Forced script override: bypasses `ForbidChangePK`.
lua_cb!(cb_set_pk_flag, |ctx, lib, l| {
    let flag = (lib.tointegerx)(l, 1, ptr::null_mut()).clamp(0, 2) as u8;
    if let Some(slot) = ctx.cur_slot_mut(l) {
        slot.view.stats.pk_mode = flag;
    }
    0
});

// `ForbidEnmity(flag)` (`0x0811fd20`): sets `m_bForbidEnmity = (flag == 1)`.
lua_cb!(cb_forbid_enmity, |ctx, lib, l| {
    let flag = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    if let Some(slot) = ctx.cur_slot_mut(l) {
        slot.view.stats.forbid_enmity = flag == 1;
    }
    0
});

// `GetLife(type)` (`0x081253b0`): `0` = current life, `1` or `2` = max life, else `nil`.
lua_cb!(cb_get_life, |ctx, lib, l| {
    let Some(p) = ctx.cur_player(l) else {
        (lib.pushnil)(l);
        return 1;
    };
    let kind = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    match kind {
        0 => (lib.pushinteger)(l, p.stats.life as i64),
        1 | 2 => (lib.pushinteger)(l, p.stats.life_max as i64),
        _ => (lib.pushnil)(l),
    }
    1
});

// `GetSkillState(skill_id)` (`0x08132800` -> `g_ReturnSkillState`):
// returns active state level (> 0) or `-1` when not present.
lua_cb!(cb_get_skill_state, |ctx, lib, l| {
    if (lib.gettop)(l) < 1 {
        (lib.pushinteger)(l, -1);
        return 1;
    }
    let Some(p) = ctx.cur_player(l) else {
        (lib.pushinteger)(l, -1);
        return 1;
    };
    let skill_id = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    let level = p
        .stats
        .skill_states
        .iter()
        .find(|s| s.skill_id as i32 == skill_id && s.remaining_frames > 0)
        .map(|s| s.level as i64)
        .unwrap_or(-1);
    (lib.pushinteger)(l, level);
    1
});

// `RemoveSkillState(skill_id)` (`0x08123650` -> `KNpc::RemoveStateSkillEffect`).
lua_cb!(cb_remove_skill_state, |ctx, lib, l| {
    if (lib.gettop)(l) < 1 {
        return 0;
    }
    let skill_id = (lib.tointegerx)(l, 1, ptr::null_mut()) as i32;
    if let Some(slot) = ctx.cur_slot_mut(l) {
        let before = slot.view.stats.skill_states.len();
        slot.view
            .stats
            .skill_states
            .retain(|s| s.skill_id as i32 != skill_id);
        if slot.view.stats.skill_states.len() != before {
            slot.outcome.skills_changed = true;
        }
    }
    0
});

// `TabFile_UnLoad(path)`: unloads a cached tab file by path or alias.
lua_cb!(cb_tabfile_unload, |ctx, lib, l| {
    if let Some(path) = read_str(lib, l, 1) {
        let key = normalize_jx_path(&path).to_ascii_lowercase();
        ctx.tab_files.remove(&key);
    }
    0
});

// `GetTripMode()`: always `0` (local server; SHXT has no cross-server travel).
lua_cb!(cb_get_trip_mode, |_ctx, lib, l| {
    (lib.pushinteger)(l, 0);
    1
});

// `GetCityOwner(city_id)` (`0x08134b00`): returns owning tong name or `""`.
lua_cb!(cb_get_city_owner, |_ctx, lib, l| {
    push_str(lib, l, "");
    1
});

// `GetIP()` (`0x08122b90`): returns `"ip : port"`.
lua_cb!(cb_get_ip, |_ctx, lib, l| {
    push_str(lib, l, "127.0.0.1 : 0");
    1
});

// `GetStringTask(id)` (`0x08127f00`).
lua_cb!(cb_get_string_task, |_ctx, lib, l| {
    push_str(lib, l, "");
    1
});

// --- String-stack padding helpers used by `script/lib/common.lua` (`strfill_*`) ---

lua_cb!(cb_right_fill_string, |ctx, lib, l| {
    let target = (lib.tointegerx)(l, 1, ptr::null_mut()).max(0) as usize;
    let pad = read_str(lib, l, 2).filter(|s| !s.is_empty()).unwrap_or_else(|| " ".to_string());
    if let Some(top) = ctx.str_stack.last_mut() {
        while top.len() < target {
            top.push_str(&pad);
        }
    }
    0
});

lua_cb!(cb_left_fill_string, |ctx, lib, l| {
    let target = (lib.tointegerx)(l, 1, ptr::null_mut()).max(0) as usize;
    let pad = read_str(lib, l, 2).filter(|s| !s.is_empty()).unwrap_or_else(|| " ".to_string());
    if let Some(top) = ctx.str_stack.last_mut() {
        while top.len() < target {
            top.insert_str(0, &pad);
        }
    }
    0
});

lua_cb!(cb_around_fill_string, |ctx, lib, l| {
    let target = (lib.tointegerx)(l, 1, ptr::null_mut()).max(0) as usize;
    let pad = read_str(lib, l, 2).filter(|s| !s.is_empty()).unwrap_or_else(|| " ".to_string());
    if let Some(top) = ctx.str_stack.last_mut() {
        let mut left = true;
        while top.len() < target {
            if left {
                top.insert_str(0, &pad);
            } else {
                top.push_str(&pad);
            }
            left = !left;
        }
    }
    0
});
