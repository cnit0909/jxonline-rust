use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageFormat, ImageSampler, ImageType};
use bevy::prelude::*;
use bevy::window::{CursorIcon, CursorOptions, CustomCursor, CustomCursorImage, PrimaryWindow, SystemCursorIcon};

use crate::files::Files;
use crate::hud_ui::PlayerStats;
use crate::inv_ui::InventoryState;
use crate::item_hover::is_carrying_item;
use crate::jx_features::ShopState;
use crate::p0_ui::P0State;
use crate::ui_manager::{UiPointerState, UiSurfaceKind};
use crate::Form;

/// The files in `cursors/` in the order of `CursorMode`, each with a copy inside the program, so
/// that the client can also run with a data root without them. A build without `data/` has empty copies.
macro_rules! artwork {
    ($($name:literal)*) => {
        [$(($name, include_bytes!(concat!(env!("OUT_DIR"), "/", $name, ".cur")) as &[u8])),*]
    };
}
const CURSOR_ARTWORK: [(&str, &[u8]); 8] = artwork!("normal" "attack" "talk" "pickup" "use" "buy" "sell" "repair");

#[derive(Clone, Copy, Default)]
pub(super) enum CursorMode {
    #[default]
    Normal,
    Attack,
    Talk,
    PickUp,
    Use,
    Buy,
    Sell,
    Repair,
}

impl CursorMode {
    pub(super) fn for_object(kind: &str) -> Option<Self> {
        if ["MapObj", "Box"]
            .iter()
            .any(|k| kind.eq_ignore_ascii_case(k))
        {
            Some(Self::Talk)
        } else if ["Item", "Money"]
            .iter()
            .any(|k| kind.eq_ignore_ascii_case(k))
        {
            Some(Self::PickUp)
        } else if kind.eq_ignore_ascii_case("Prop") {
            Some(Self::Use)
        } else {
            None
        }
    }
}

#[derive(Resource)]
pub(super) struct GameCursor {
    pub(super) mode: CursorMode,
    icons: [CursorIcon; 8],
}

type CursorImage = (Image, (u16, u16));

pub(super) fn load(mut commands: Commands, files: Res<Files>, mut images: ResMut<Assets<Image>>) {
    use SystemCursorIcon::{ContextMenu, Copy, Crosshair, Default as Arrow, Grab, Pointer};
    let fallbacks = [Arrow, Crosshair, ContextMenu, Grab, Pointer, Copy, Copy, Pointer];
    let icons = std::array::from_fn(|index| match cursor_image(&files, index) {
        Some((image, hotspot)) => CustomCursor::Image(CustomCursorImage {
            handle: images.add(image),
            hotspot,
            ..default()
        })
        .into(),
        None => {
            warn!("no cursor {}, using a system cursor", CURSOR_ARTWORK[index].0);
            fallbacks[index].into()
        }
    });

    commands.insert_resource(GameCursor {
        mode: CursorMode::Normal,
        icons,
    });
}

pub(super) fn apply(
    mut commands: Commands,
    form: Res<Form>,
    cursor: Res<GameCursor>,
    shop: Res<ShopState>,
    pointer: Res<UiPointerState>,
    windows: Query<(Entity, &Window, Option<&CursorIcon>), With<PrimaryWindow>>,
) {
    let Ok((entity, window, current)) = windows.single() else {
        return;
    };
    let system_arrow = CursorIcon::default();
    let desired = if window.focused && window.cursor_position().is_some() {
        let mode = if !form.in_game {
            CursorMode::Normal
        } else if shop.open && shop.sell_mode {
            CursorMode::Sell
        } else if shop.open && shop.repair_mode {
            CursorMode::Repair
        } else if shop.open && pointer.allows(UiSurfaceKind::ShopModal) {
            CursorMode::Buy
        } else {
            cursor.mode
        };
        &cursor.icons[mode as usize]
    } else {
        &system_arrow
    };
    if current.unwrap_or(&system_arrow) != desired {
        commands.entity(entity).insert(desired.clone());
    }
}

/// The carried item takes the place of the cursor (`Wnd_RenderWindows`).
pub(super) fn hide_behind_item(
    form: Res<Form>,
    inv: Res<InventoryState>,
    p0: Res<P0State>,
    stats: Res<PlayerStats>,
    mut windows: Query<&mut CursorOptions, With<PrimaryWindow>>,
) {
    let visible = !is_carrying_item(&form, &inv, &p0, &stats);
    for mut options in &mut windows {
        if options.visible != visible {
            options.visible = visible;
        }
    }
}

fn cursor_image(files: &Files, index: usize) -> Option<CursorImage> {
    let (name, copy) = CURSOR_ARTWORK[index];
    let file = files.read(&format!("cursors/{name}.cur"));
    file.and_then(|bytes| decode_cursor(&bytes)).or_else(|| decode_cursor(copy))
}

fn decode_cursor(bytes: &[u8]) -> Option<CursorImage> {
    let [0, 0, 2, 0, count_lo, count_hi, ..] = bytes else {
        return None;
    };
    let count = usize::from(u16::from_le_bytes([*count_lo, *count_hi]));
    let directory_end = 6 + count * 16;
    let directory = bytes.get(6..directory_end)?;
    directory.chunks_exact(16).find_map(|entry| {
        let hotspot = (
            u16::from_le_bytes(entry[4..6].try_into().ok()?),
            u16::from_le_bytes(entry[6..8].try_into().ok()?),
        );
        let size = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
        if offset < directory_end {
            return None;
        }
        let bitmap = bytes.get(offset..offset.checked_add(size)?)?;

        // An ICO entry uses the same bitmap and transparency mask as CUR.
        // Decode this entry alone so the image and hotspot come from the same entry.
        let mut ico = vec![0, 0, 1, 0, 1, 0];
        ico.extend_from_slice(&entry[..4]);
        ico.extend_from_slice(&[1, 0, 0, 0]);
        ico.extend_from_slice(&entry[8..12]);
        ico.extend_from_slice(&22u32.to_le_bytes());
        ico.extend_from_slice(bitmap);

        let image = Image::from_buffer(
            &ico,
            ImageType::Format(ImageFormat::Ico),
            CompressedImageFormats::NONE,
            true,
            ImageSampler::Default,
            RenderAssetUsages::MAIN_WORLD,
        )
        .ok()?;
        (u32::from(hotspot.0) < image.width() && u32::from(hotspot.1) < image.height())
            .then_some((image, hotspot))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(no_client_data, ignore = "cần data/client")]
    fn loads_all_bundled_cursors_without_external_files() {
        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .insert_resource(Files::scan_with_pak(std::path::Path::new("no data"), None))
            .add_systems(Startup, load);
        app.update();

        let cursor = app.world().resource::<GameCursor>();
        let images = app.world().resource::<Assets<Image>>();
        let expected = [(5, 5), (5, 5), (8, 21), (7, 12), (5, 5), (2, 2), (2, 2), (2, 2)];
        for (icon, hotspot) in cursor.icons.iter().zip(expected) {
            let CursorIcon::Custom(CustomCursor::Image(icon)) = icon else {
                panic!("expected a bundled cursor image");
            };
            assert_eq!(icon.hotspot, hotspot);
            let image = images.get(&icon.handle).unwrap();
            assert_eq!((image.width(), image.height()), (32, 32));
        }
    }

    #[test]
    fn a_cursor_of_the_data_wins_over_the_copy_in_the_program() {
        let dir = std::env::temp_dir().join(format!("jx-client-cursor-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("cursors")).unwrap();
        // One black pixel of 32 bits, with the hotspot on it.
        let mut cur = vec![0, 0, 2, 0, 1, 0, 1, 1, 0, 0, 0, 0, 0, 0, 48, 0, 0, 0, 22, 0, 0, 0];
        cur.extend([40, 0, 0, 0, 1, 0, 0, 0, 2, 0, 0, 0, 1, 0, 32, 0]);
        cur.extend([0; 24]);
        cur.extend([0, 0, 0, 255, 0, 0, 0, 0]);
        std::fs::write(dir.join("cursors/talk.cur"), cur).unwrap();
        let (image, hotspot) = cursor_image(&Files::scan_with_pak(&dir, None), 2).unwrap();
        assert_eq!(((image.width(), image.height()), hotspot), ((1, 1), (0, 0)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn paletted_cursor_preserves_hotspot_and_transparency() {
        // A two-pixel, 8-bit CUR with a black/red palette and the first pixel masked out.
        let mut cur = vec![
            0, 0, 2, 0, 1, 0, // CUR header
            2, 1, 2, 0, 1, 0, 0, 0, 56, 0, 0, 0, 22, 0, 0, 0, // directory entry
            40, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 1, 0, 8, 0, // bitmap header
            0, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0,
        ];
        cur.extend_from_slice(&[0, 0, 0, 0, 0, 0, 255, 0]); // palette
        cur.extend_from_slice(&[0, 1, 0, 0]); // color indices and padding
        cur.extend_from_slice(&[0x80, 0, 0, 0]); // transparency mask and padding

        let (image, hotspot) = decode_cursor(&cur).unwrap();
        assert_eq!(hotspot, (1, 0));
        assert_eq!(image.data.unwrap(), [0, 0, 0, 0, 255, 0, 0, 255]);
        assert!(decode_cursor(&cur[..cur.len() - 1]).is_none());
    }
}
