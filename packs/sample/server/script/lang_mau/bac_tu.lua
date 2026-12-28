Include("\\script\\lang_mau\\nhiem_vu.lua")

function main()
	local buoc = GetTask(NV_BUOC)
	if buoc == 0 then
		Say("Bác Tư: Heo rừng phá hết ruộng khoai phía bắc làng rồi. Cháu hạ giúp bác ba con được không?", 2,
			"Để cháu lo!/nhan", "Cháu đang bận./khong")
	elseif buoc == 1 and GetTask(NV_DA_HA) < NV_CAN_HA then
		Talk(1, "", "Bác Tư: Cháu mới hạ " .. GetTask(NV_DA_HA) .. "/" .. NV_CAN_HA .. " con. Chúng ở phía bắc làng.")
	elseif buoc == 1 then
		SetTask(NV_BUOC, 2)
		Earn(1000)
		AddOwnExp(500)
		Talk(1, "", "Bác Tư: Ruộng khoai yên rồi! Cháu cầm lấy ít bạc này.")
	else
		Talk(1, "", "Bác Tư: Nhờ cháu mà năm nay làng được mùa khoai.")
	end
end

function nhan()
	SetTask(NV_BUOC, 1)
	SetTask(NV_DA_HA, 0)
	Msg2Player("Nhiệm vụ: hạ ba con heo rừng ở phía bắc làng.")
end

function khong()
end
