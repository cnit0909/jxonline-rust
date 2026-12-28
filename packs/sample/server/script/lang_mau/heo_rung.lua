Include("\\script\\lang_mau\\nhiem_vu.lua")

function OnDeath()
	if GetTask(NV_BUOC) ~= 1 or GetTask(NV_DA_HA) >= NV_CAN_HA then
		return
	end
	SetTask(NV_DA_HA, GetTask(NV_DA_HA) + 1)
	Msg2Player("Heo rừng: " .. GetTask(NV_DA_HA) .. "/" .. NV_CAN_HA)
end
