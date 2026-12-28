# Gói dữ liệu

Một gói là một thư mục có `pack.json` và các file chữ, script, hình của một game. Engine và các module không biết tên gói nào: đổi gói thì đổi game, không cần biên dịch lại.

- `jx`: game gốc. Dữ liệu lớn của nó nằm trong `data/`, còn gói chỉ giữ các bảng và danh sách module.
- `sample`: gói mẫu, một làng nhỏ có một người và một nhiệm vụ. Chỉ có file chữ.

```bash
cargo run --release -p solo -- packs/sample
```

## Làm một gói mới

1. Chép `packs/sample` thành `packs/<tên gói>`.
2. Sửa `pack.json`. `id` chỉ dùng `a-z`, `0-9` và `-`. Mỗi `id` có chỗ lưu nhân vật riêng.
3. Sửa các file trong `server/`, rồi chạy `cargo run --release -p solo -- packs/<tên gói>`.

### `pack.json`

| Trường | Ý nghĩa |
|---|---|
| `id`, `name` | Mã và tên của gói |
| `base` | Gói nằm bên dưới, là thư mục cạnh gói này. Bỏ trống nếu không cần |
| `start` | Bản đồ `map` nơi nhân vật mới bắt đầu, và vị trí `x`, `y` nếu muốn |
| `modules` | Module được bật: `ladder`, `trade`, `enchase`, `quest-guide`, `admin-card`, `simbot`. Danh sách rỗng là tắt hết, không ghi thì theo `base` |
| `server`, `client` | Các thư mục dữ liệu của gói, thư mục đầu nằm trên cùng |
| `hide` | File của lớp dưới mà gói này bỏ đi |

### File trong gói che file bên dưới

Khi cần một file, game tìm trong gói trước, rồi tới gói `base`, cuối cùng là `data/`. File trong gói thay **cả** file cùng đường dẫn ở lớp dưới, không trộn từng dòng.

| File trong `sample/server` | Việc nó làm |
|---|---|
| `maps/WorldSet.ini` | Danh sách bản đồ được mở. Gói mẫu chỉ mở bản đồ 175 và dùng lại nền đất của game gốc |
| `settings/map_rules.txt` | Vùng an toàn và luật riêng của bản đồ |
| `settings/placed_npcs.txt` | Người và quái đặt thêm |
| `script/lang_mau/*.lua` | Lời thoại và nhiệm vụ |

Các bảng có cột cách nhau bằng phím Tab và lưu bằng UTF-8.

### Đặt người và quái

Mỗi dòng của `placed_npcs.txt` là một người hoặc một con quái:

- `Template`: số dòng trong `settings/npcs.txt`, dòng đầu dưới tiêu đề là 0.
- `Kind`: `3` là người nói chuyện được, `0` là quái.
- `CellX`, `CellY`: vị trí theo ô. Một ô là 32 đơn vị, nên ô bằng tọa độ chia 32.
- `Script`: script chạy hàm `main` khi nói chuyện, hoặc hàm `OnDeath` khi quái bị hạ.

### Viết nhiệm vụ

`bac_tu.lua` cho người, `heo_rung.lua` cho quái, `nhiem_vu.lua` giữ các số dùng chung.

- `SetTask(số, giá trị)` và `GetTask(số)` lưu cùng nhân vật, nên thoát ra mở lại vẫn còn. Mỗi nhiệm vụ dùng số riêng.
- `Say(câu hỏi, số lựa chọn, "chữ/hàm", ...)` cho chọn, `Talk(số trang, hàm sau cùng, "trang 1", ...)` chỉ nói.
- `Earn(bạc)` và `AddOwnExp(kinh nghiệm)` để thưởng, `Msg2Player(chữ)` để báo tin.

### Thêm hình

Khi game cần `ten.spr`, gói có thể đưa `ten.png` cùng `ten.ron` ở đúng thư mục đó, trong lớp `client`. PNG chứa mọi khung hình xếp thành lưới, từ trái sang phải rồi xuống dòng. RON mô tả lưới:

```ron
(
    frame: (128, 192),  // cỡ một khung, tính bằng pixel của PNG
    columns: 8,         // số khung trên một dòng
    frames: 64,         // tổng số khung của mọi hướng, hết hướng này tới hướng kia
    directions: 8,
    frame_ms: 90,       // thời gian của một khung
    anchor: (64, 180),  // điểm chân, đặt đúng vị trí của nhân vật hay vật
    scale: 0.5,         // cỡ trên màn hình của một pixel
)
```

- Chỉ `frame` là bắt buộc. Không ghi thì `columns`, `frames`, `directions` và `scale` là 1, `frame_ms` là 0, `anchor` là góc trên bên trái.
- `scale: 0.5` cho hình nét trên màn hình Retina: hình có gấp đôi chi tiết nhưng chiếm cùng chỗ.
- File `.spr` vẫn dùng được như trước. Nếu một lớp có cả hai thì PNG được dùng, còn `.spr` của lớp trên thắng PNG của lớp dưới.

Tên file và thư mục mới dùng tiếng Việt không dấu, chữ thường, dạng `snake_case`.
