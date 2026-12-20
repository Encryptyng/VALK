//! Inventory title, rarity, item-specific lore and F3+H formatting. Order follows HideFlags.

use super::unbreakable;
use valkyria_nbt::{ItemStack, item_name};
use valkyria_ui::book_and_tooltips::vanilla_item_display_name;

pub(super) fn format_pretty_id_name(item_id: i16) -> String {
    let raw = item_name(item_id);
    raw.split('_')
        .map(|w| {
            let mut chs = w.chars();
            match chs.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chs.as_str()),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn format_pretty_name(stack: &ItemStack) -> String {
    if let Some(custom) = stack.display_name() {
        return custom.to_owned();
    }
    // Exact vanilla 1.8.9 `ItemEditableBook.getItemStackDisplayName` (`ItemEditableBook.java:41-51`):
    // Written Books (`387`) display their NBT `title` (un-italicized) when present & non-empty.
    if stack.item_id == 387
        && let Some(title) = stack.nbt.as_ref().and_then(|n| n.get_string("title")).filter(|t| !t.is_empty())
    {
        return title.to_owned();
    }
    if stack.item_id > 0
        && let Some(name) = vanilla_item_display_name(stack.item_id as u16, stack.damage.max(0) as u16)
    {
        return name.to_owned();
    }
    format_pretty_id_name(stack.item_id)
}

/// Exact vanilla 1.8.9 `Item.getHasSubtypes()` check (`Item.java:308-764`).
///
/// Returns `true` ONLY for blocks/items registered with `setHasSubtypes(true)`
/// (`ItemMultiTexture`, `ItemCloth`, `ItemColored(_, true)`, `ItemLeaves`, `ItemSlab`,
/// `ItemSnow`, `ItemAnvilBlock`, `ItemDoublePlant`, `ItemCoal`, `ItemAppleGold`,
/// `ItemFishFood`, `ItemDye`, `ItemMap`, `ItemPotion`, `ItemMonsterPlacer`,
/// `ItemSkull`, `ItemBanner`) — NEVER for damageable tools, weapons, or armor.
pub const fn item_has_subtypes(item_id: i16) -> bool {
    matches!(
        item_id,
        1 // stone
        | 3 // dirt
        | 5 // planks
        | 6 // sapling
        | 12 // sand
        | 17 // log
        | 18 // leaves
        | 19 // sponge
        | 24 // sandstone
        | 31 // tallgrass
        | 35 // wool
        | 37 // yellow_flower
        | 38 // red_flower
        | 44 // stone_slab
        | 78 // snow_layer
        | 95 // stained_glass
        | 97 // monster_egg
        | 98 // stonebrick
        | 126 // wooden_slab
        | 139 // cobblestone_wall
        | 145 // anvil
        | 155 // quartz_block
        | 159 // stained_hardened_clay
        | 160 // stained_glass_pane
        | 161 // leaves2
        | 162 // log2
        | 168 // prismarine
        | 171 // carpet
        | 175 // double_plant
        | 179 // red_sandstone
        | 182 // stone_slab2
        | 263 // coal
        | 322 // golden_apple
        | 349 // fish
        | 350 // cooked_fish
        | 351 // dye
        | 358 // filled_map
        | 373 // potion
        | 383 // spawn_egg
        | 397 // skull
        | 425 // banner
    )
}

/// Resolves vanilla 1.8.9 rarity formatting prefix (`§f` / `§e` / `§b` / `§d`), including
/// Dragon Egg (`122` -> `§d` Epic), Golden Apples (`322`), Enchanted Books (`403`),
/// Nether Star (`399`), Beacon (`138`), Bottle o' Enchanting (`384`), Skulls (`397`),
/// and Music Discs (`2256..=2267`).
pub(super) fn resolve_item_rarity_code(item_id: i16, damage: i16, enchanted: bool) -> &'static str {
    if item_id == 122 {
        return valkyria_ui::book_and_tooltips::ItemRarity::Epic.color_code();
    }
    let rarity_input = valkyria_ui::book_and_tooltips::TooltipItemInput {
        item_id: item_id.max(0) as u16,
        damage,
        enchantments: if enchanted { vec![(0, 1)] } else { Vec::new() },
        ..Default::default()
    };
    valkyria_ui::book_and_tooltips::resolve_item_rarity(&rarity_input).color_code()
}

/// Formats item title with vanilla 1.8.9 rarity color (`§e`/`§b`/`§d`) & italic custom NBT name (`§o`).
pub(super) fn format_vanilla_tooltip_title(stack: &ItemStack) -> String {
    let custom = stack.display_name().is_some();
    let ench_list = valkyria_nbt::combat_and_enchants::extract_enchantments(stack);
    let has_raw_ench = matches!(
        stack.nbt.as_ref().and_then(|n| n.get("ench")),
        Some(valkyria_nbt::NbtTag::List(v)) if !v.is_empty()
    );
    let rarity = resolve_item_rarity_code(stack.item_id, stack.damage, !ench_list.is_empty() || has_raw_ench);
    let raw = format_pretty_name(stack);
    if custom { format!("{rarity}§o{raw}") } else { format!("{rarity}{raw}") }
}

pub(super) fn potion_effect_name_and_bad(eff_id: u8) -> (&'static str, bool) {
    let name = valkyria_ui::book_and_tooltips::potion_display_name(eff_id).unwrap_or("Effect");
    let is_bad = matches!(eff_id, 2 | 4 | 7 | 9 | 15 | 17 | 18 | 19 | 20);
    (name, is_bad)
}

fn parse_firework_explosion_nbt(
    c: &valkyria_nbt::NbtCompound,
) -> valkyria_ui::book_and_tooltips::FireworkExplosionTooltip {
    let explosion_type =
        c.get_byte("Type").map(|v| v as u8).or_else(|| c.get_int("Type").map(|v| v as u8)).unwrap_or(0);
    let colors = match c.get("Colors") {
        Some(valkyria_nbt::NbtTag::IntArray(arr)) => arr.iter().map(|&v| (v as u32) & 0xFF_FFFF).collect(),
        _ => Vec::new(),
    };
    let fade_colors = match c.get("FadeColors") {
        Some(valkyria_nbt::NbtTag::IntArray(arr)) => arr.iter().map(|&v| (v as u32) & 0xFF_FFFF).collect(),
        _ => Vec::new(),
    };
    let trail = c.get_bool("Trail").unwrap_or(false);
    let flicker = c.get_bool("Flicker").unwrap_or(false);
    valkyria_ui::book_and_tooltips::FireworkExplosionTooltip { explosion_type, colors, fade_colors, trail, flicker }
}

fn format_ticks_mmss(ticks: i32) -> String {
    let total_secs = (ticks.max(0)) / 20;
    let mins = total_secs / 60;
    let secs = total_secs % 60;
    format!("{mins}:{secs:02}")
}

fn format_potion_amplifier(amp: i32) -> String {
    if amp <= 0 {
        return String::new();
    }
    let level = (amp + 1).clamp(1, i16::MAX as i32) as i16;
    format!(" {}", valkyria_ui::book_and_tooltips::format_roman_numeral(level))
}

/// Formats a floating-point number identically to vanilla 1.8.9 `ItemStack.DECIMALFORMAT`
/// (`new DecimalFormat("#.###")`, `ItemStack.java:38`).
fn format_decimal_3(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_owned();
    }
    let rounded = (value * 1000.0).round() / 1000.0;
    let clean = if rounded == 0.0 { 0.0 } else { rounded };
    let mut s = format!("{clean:.3}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

/// Exact vanilla 1.8.9 `en_US.lang` `attribute.name.*` display label (`SharedMonsterAttributes.java`).
fn attribute_display_name(attr_name: &str) -> &str {
    match attr_name {
        "generic.maxHealth" => "Max Health",
        "generic.followRange" => "Mob Follow Range",
        "generic.knockbackResistance" => "Knockback Resistance",
        "generic.movementSpeed" => "Speed",
        "generic.attackDamage" => "Attack Damage",
        "horse.jumpStrength" => "Horse Jump Strength",
        "zombie.spawnReinforcements" => "Zombie Reinforcements",
        other => other,
    }
}

/// Formats a single vanilla 1.8.9 attribute modifier line (`ItemStack.java:524-550`,
/// `ItemPotion.java:225-251`), returning `None` for zero / non-finite amounts.
fn format_attribute_modifier_line(label: &str, amount: f64, op: i32) -> Option<String> {
    if !amount.is_finite() || amount == 0.0 {
        return None;
    }
    let is_pct = op == 1 || op == 2;
    let display_val = if is_pct { amount * 100.0 } else { amount };
    let pct = if is_pct { "%" } else { "" };
    if amount > 0.0 {
        Some(format!("§9+{}{pct} {label}", format_decimal_3(display_val)))
    } else {
        Some(format!("§c-{}{pct} {label}", format_decimal_3(-display_val)))
    }
}

/// Exact vanilla 1.8.9 `Potion.java` + `PotionAttackDamage.java` attribute modifiers
/// rendered under `"§5When Applied:"` (`ItemPotion.java:188-253`).
fn potion_attribute_modifier(eff_id: u8, amp: i32) -> Option<(&'static str, f64, i32)> {
    let mult = (amp.max(0) + 1) as f64;
    match eff_id {
        // Potion.moveSpeed (+20% Speed per level, op 2)
        1 => Some(("Speed", 0.200_000_002_980_232_24 * mult, 2)),
        // Potion.moveSlowdown (-15% Speed per level, op 2)
        2 => Some(("Speed", -0.150_000_005_960_464_48 * mult, 2)),
        // PotionAttackDamage (Strength: +130% Attack Damage per level, op 2)
        5 => Some(("Attack Damage", 1.3 * mult, 2)),
        // PotionAttackDamage (Weakness: -0.5 Attack Damage per level, op 0)
        18 => Some(("Attack Damage", -0.5 * mult, 0)),
        // Potion.healthBoost (+4 Max Health per level, op 0)
        21 => Some(("Max Health", 4.0 * mult, 0)),
        _ => None,
    }
}

/// Exact vanilla 1.8.9 `en_US.lang` `item.record.<name>.desc` subtitle (`ItemRecord.java:45-51`).
const fn music_disc_desc(item_id: i16) -> Option<&'static str> {
    match item_id {
        2256 => Some("C418 - 13"),
        2257 => Some("C418 - cat"),
        2258 => Some("C418 - blocks"),
        2259 => Some("C418 - chirp"),
        2260 => Some("C418 - far"),
        2261 => Some("C418 - mall"),
        2262 => Some("C418 - mellohi"),
        2263 => Some("C418 - stal"),
        2264 => Some("C418 - strad"),
        2265 => Some("C418 - ward"),
        2266 => Some("C418 - 11"),
        2267 => Some("C418 - wait"),
        _ => None,
    }
}

/// Resolves a `CanDestroy` / `CanPlaceOn` block entry (`Block.getBlockFromName` +
/// `Block.getLocalizedName`, `Block.java:141-152`, `ItemStack.java:565-588`), returning
/// `"missingno"` for unrecognized block identifiers.
fn resolve_can_block_display_name(raw: &str) -> String {
    let key = if let Some((ns, path)) = raw.split_once(':') {
        if ns.eq_ignore_ascii_case("minecraft") {
            path.to_ascii_lowercase()
        } else {
            return "missingno".to_owned();
        }
    } else {
        raw.to_ascii_lowercase()
    };

    let matched_id = (0i16..=197)
        .find(|&id| item_name(id) == key)
        .or_else(|| raw.parse::<i16>().ok().filter(|id| (0..=197).contains(id)));

    if let Some(id) = matched_id {
        vanilla_item_display_name(id as u16, 0).map(str::to_owned).unwrap_or_else(|| format_pretty_id_name(id))
    } else {
        "missingno".to_owned()
    }
}

/// Exact vanilla 1.8.9 `Item.itemModifierUUID` (`CB3F55D3-645C-4F38-A497-9C13A33DB5CF`, `Item.java:50`).
const ITEM_MODIFIER_UUID_MOST: i64 = 0xCB3F_55D3_645C_4F38u64 as i64;
const ITEM_MODIFIER_UUID_LEAST: i64 = 0xA497_9C13_A33D_B5CFu64 as i64;

/// Reads a numeric NBT tag (`Double`/`Float`/`Int`/`Long`/`Short`/`Byte`) as `f64`.
fn nbt_get_number_f64(c: &valkyria_nbt::NbtCompound, key: &str) -> Option<f64> {
    match c.get(key)? {
        valkyria_nbt::NbtTag::Double(v) => Some(*v),
        valkyria_nbt::NbtTag::Float(v) => Some(f64::from(*v)),
        valkyria_nbt::NbtTag::Int(v) => Some(f64::from(*v)),
        valkyria_nbt::NbtTag::Long(v) => Some(*v as f64),
        valkyria_nbt::NbtTag::Short(v) => Some(f64::from(*v)),
        valkyria_nbt::NbtTag::Byte(v) => Some(f64::from(*v)),
        _ => None,
    }
}

/// Builds vanilla 1.8.9 default (+ optional `F3+H` advanced) tooltip sub-lines
/// matching `ItemStack.getTooltip(player, advanced)` (`ItemStack.java:474-603`).
pub(super) fn build_default_tooltip_lore_ex(stack: &ItemStack, advanced: bool) -> Vec<String> {
    let mut lines = Vec::new();
    let hide_flags = stack.nbt.as_ref().and_then(|n| n.get_int("HideFlags")).unwrap_or(0);

    // `Item.addInformation` (`ItemStack.java:474-476`, gated by `HideFlags & 32`):
    //    Enchanted Book (`403`), Potions (`373`), Written Book (`387`), Music Discs (`2256..=2267`),
    //    Filled Map (`358`), Firework Rocket (`401`) & Firework Star (`402`).
    if (hide_flags & 32) == 0 {
        append_item_details(stack, advanced, &mut lines);
    }
    // Active item enchantments (`ench` tag, `ItemStack.java:479-490`, gated by `HideFlags & 1`)
    if (hide_flags & 1) == 0 {
        for e in valkyria_nbt::combat_and_enchants::extract_applied_enchantments(stack) {
            if let Some(line) = valkyria_ui::book_and_tooltips::format_enchantment_line(e.id.id() as u16, e.level) {
                lines.push(format!("§7{line}"));
            }
        }
    }

    // Leather Armor `Dyed` / `Color: #RRGGBB` (`ItemStack.java:494-500`)
    if matches!(stack.item_id, 298..=301)
        && let Some(rgb) = stack.nbt.as_ref().and_then(|n| n.get_compound("display")).and_then(|d| d.get_int("color"))
    {
        if advanced {
            lines.push(format!("§7Color: #{:06X}", (rgb as u32) & 0xFF_FFFF));
        } else {
            lines.push("§7§oDyed".to_owned());
        }
    }

    // Custom NBT Lore lines (`ItemStack.java:502-509`)
    for l in stack.lore() {
        lines.push(format!("§5§o{l}"));
    }

    // Attribute Modifiers (`ItemStack.java:513-552, 674-692`, gated by `HideFlags & 2`):
    //    Custom `AttributeModifiers` NBT list replaces default weapon/tool attack damage.
    if (hide_flags & 2) == 0 {
        append_attribute_modifiers(stack, &mut lines);
    }
    if hide_flags & 4 == 0 && unbreakable(stack) {
        lines.push("§9Unbreakable".to_owned());
    }

    // Both adventure restrictions share list handling, with separate HideFlags bits.
    if hide_flags & 8 == 0 {
        append_block_list(stack, "CanDestroy", "§7Can break:", &mut lines);
    }
    if hide_flags & 16 == 0 {
        append_block_list(stack, "CanPlaceOn", "§7Can be placed on:", &mut lines);
    }
    if advanced {
        if !unbreakable(stack)
            && let Some(max_d) = valkyria_ui::book_and_tooltips::item_max_durability(stack.item_id)
            && stack.damage > 0
        {
            let rem = (max_d - stack.damage).max(0);
            lines.push(format!("§7Durability: {rem} / {max_d}"));
        }
        let reg = item_name(stack.item_id).to_lowercase().replace(' ', "_");
        lines.push(format!("§8minecraft:{reg}"));
        if let Some(nbt) = &stack.nbt {
            let count = nbt.entries().len();
            if count > 0 {
                lines.push(format!("§8NBT: {count} tag(s)"));
            }
        }
    }

    lines
}

fn append_block_list(stack: &ItemStack, key: &str, title: &str, lines: &mut Vec<String>) {
    let Some(list) = stack.nbt.as_ref().and_then(|n| n.get_list(key)) else {
        return;
    };
    let mut entries = list
        .iter()
        .filter_map(|tag| match tag {
            valkyria_nbt::NbtTag::String(s) => Some(s.as_str()),
            _ => None,
        })
        .peekable();
    if entries.peek().is_some() {
        lines.push(String::new());
        lines.push(title.to_owned());
        for raw in entries {
            lines.push(format!("§8{}", resolve_can_block_display_name(raw)));
        }
    }
}

fn append_attribute_modifiers(stack: &ItemStack, lines: &mut Vec<String>) {
    let sharp_bonus: f64 = valkyria_nbt::combat_and_enchants::extract_applied_enchantments(stack)
        .into_iter()
        .filter(|e| e.id.id() == 16)
        .map(|e| f64::from(e.level) * 1.25)
        .sum();

    if let Some(custom_attrs) = stack.nbt.as_ref().and_then(|n| n.get_list("AttributeModifiers")) {
        let mut attr_lines = Vec::new();
        for entry in custom_attrs {
            let valkyria_nbt::NbtTag::Compound(c) = entry else {
                continue;
            };
            let Some(attr_name) = c.get_string("AttributeName").filter(|s| !s.is_empty()) else {
                continue;
            };
            let Some(mut amount) = nbt_get_number_f64(c, "Amount") else {
                continue;
            };
            let op = c
                .get_int("Operation")
                .or_else(|| c.get_byte("Operation").map(i32::from))
                .or_else(|| c.get_short("Operation").map(i32::from))
                .unwrap_or(0);
            // Exact `ItemStack.java:520-522`: apply Sharpness when UUID matches `Item.itemModifierUUID`
            if c.get_long("UUIDMost") == Some(ITEM_MODIFIER_UUID_MOST)
                && c.get_long("UUIDLeast") == Some(ITEM_MODIFIER_UUID_LEAST)
            {
                amount += sharp_bonus;
            }
            let label = attribute_display_name(attr_name);
            if let Some(line) = format_attribute_modifier_line(label, amount, op) {
                attr_lines.push(line);
            }
        }
        if !attr_lines.is_empty() {
            lines.push(String::new());
            lines.extend(attr_lines);
        }
    } else {
        let base_dmg: Option<f64> = match stack.item_id {
            276 => Some(7.0),       // Diamond Sword
            267 => Some(6.0),       // Iron Sword
            272 => Some(5.0),       // Stone Sword
            268 | 283 => Some(4.0), // Wood / Gold Sword
            279 => Some(6.0),       // Diamond Axe
            258 => Some(5.0),       // Iron Axe
            275 => Some(4.0),       // Stone Axe
            271 | 286 => Some(3.0), // Wood / Gold Axe
            278 => Some(5.0),       // Diamond Pickaxe
            257 => Some(4.0),       // Iron Pickaxe
            274 => Some(3.0),       // Stone Pickaxe
            270 | 285 => Some(2.0), // Wood / Gold Pickaxe
            277 => Some(4.0),       // Diamond Shovel
            256 => Some(3.0),       // Iron Shovel
            273 => Some(2.0),       // Stone Shovel
            269 | 284 => Some(1.0), // Wood / Gold Shovel
            _ => None,
        };
        if let Some(dmg) = base_dmg
            && let Some(line) = format_attribute_modifier_line("Attack Damage", dmg + sharp_bonus, 0)
        {
            lines.push(String::new());
            lines.push(line);
        }
    }
}

fn append_item_details(stack: &ItemStack, advanced: bool, lines: &mut Vec<String>) {
    // Enchanted Book (`403`, `ItemEnchantedBook.java:36-48`)
    if stack.item_id == 403 {
        for e in valkyria_nbt::combat_and_enchants::extract_stored_enchantments(stack) {
            if let Some(line) = valkyria_ui::book_and_tooltips::format_enchantment_line(e.id.id() as u16, e.level) {
                lines.push(format!("§7{line}"));
            }
        }
    }

    // Potions (`373`, `ItemPotion.java:180-255`):
    //     `CustomPotionEffects` NBT takes precedence over damage bits, splash potions
    //     (`damage & 0x4000 != 0`) apply exact vanilla 75% duration, and effects with
    //     attribute modifiers emit `""` + `"§5When Applied:"` + blue/red attribute lines.
    if stack.item_id == 373 {
        append_potion_details(stack, lines);
    }
    // Written Book (`387`, `ItemEditableBook.java:54-64`)
    if stack.item_id == 387
        && let Some(nbt) = stack.nbt.as_ref()
    {
        if let Some(author) = nbt.get_string("author")
            && !author.is_empty()
        {
            lines.push(format!("§7by {author}"));
        }
        let generation = nbt.get_int("generation").unwrap_or(0);
        let gen_label = match generation {
            0 => "Original",
            1 => "Copy of original",
            2 => "Copy of a copy",
            _ => "Tattered",
        };
        lines.push(format!("§7{gen_label}"));
    }

    // Music Discs (`2256..=2267`, `ItemRecord.java:45-51`)
    if let Some(desc) = music_disc_desc(stack.item_id) {
        lines.push(format!("§7{desc}"));
    }

    // Filled Map (`358`, `ItemMap.java:213-222`): under F3+H without world `MapData`,
    //     vanilla emits `"Unknown map"` (when `!advanced`, `#<damage>` is on the title line).
    if advanced && stack.item_id == 358 {
        lines.push("§7Unknown map".to_owned());
    }

    // Firework Rocket (`401`, `ItemFirework.java:30-56`) & Firework Star (`402`, `ItemFireworkCharge.java:56-140`)
    if stack.item_id == 401
        && let Some(fw) = stack.nbt.as_ref().and_then(|n| n.get_compound("Fireworks"))
    {
        if let Some(flight) = fw.get_byte("Flight").map(|v| v as u8).or_else(|| fw.get_int("Flight").map(|v| v as u8)) {
            lines.push(format!("§7Flight Duration: {flight}"));
        }
        if let Some(valkyria_nbt::NbtTag::List(exps)) = fw.get("Explosions") {
            for entry in exps {
                if let valkyria_nbt::NbtTag::Compound(c) = entry {
                    let exp = parse_firework_explosion_nbt(c);
                    let exp_lines = valkyria_ui::book_and_tooltips::format_firework_explosion_lines(&exp);
                    for (idx, line) in exp_lines.into_iter().enumerate() {
                        if idx == 0 {
                            lines.push(format!("§7{line}"));
                        } else {
                            lines.push(format!("§7  {line}"));
                        }
                    }
                }
            }
        }
    } else if stack.item_id == 402
        && let Some(c) = stack.nbt.as_ref().and_then(|n| n.get_compound("Explosion"))
    {
        let exp = parse_firework_explosion_nbt(c);
        for line in valkyria_ui::book_and_tooltips::format_firework_explosion_lines(&exp) {
            lines.push(format!("§7{line}"));
        }
    }
}

/// A nonempty custom list takes precedence, even if none of its entries have a valid ID.
fn append_potion_details(stack: &ItemStack, lines: &mut Vec<String>) {
    let mut resolved_effects: Vec<(u8, i32, i32)> = Vec::new();
    let mut has_custom_effects = false;
    if let Some(custom) = super::custom_potion_effects(stack) {
        has_custom_effects = true;
        for (eff_id, amp, c) in custom {
            resolved_effects.push((eff_id, amp, c.get_int("Duration").unwrap_or(0)));
        }
    } else if stack.damage != 0 {
        let dmg = stack.damage as u16;
        let base_id = dmg & 0x0F;
        let tier2 = (dmg & 0x20) != 0;
        let extended = (dmg & 0x40) != 0;
        let is_splash = (dmg & 0x4000) != 0;
        // Exact vanilla 1.8.9 base ticks (`PotionHelper.java:355-372`): splash scales by 0.75!
        let potion_spec: Option<(u8, i32, bool)> = match base_id {
            1 => Some((
                10,
                if tier2 {
                    450
                } else if extended {
                    2400
                } else {
                    900
                },
                tier2,
            )), // Regeneration
            2 => Some((
                1,
                if tier2 {
                    1800
                } else if extended {
                    9600
                } else {
                    3600
                },
                tier2,
            )), // Speed
            3 => Some((12, if extended { 9600 } else { 3600 }, false)), // Fire Resistance
            4 => Some((
                19,
                if tier2 {
                    450
                } else if extended {
                    2400
                } else {
                    900
                },
                tier2,
            )), // Poison
            5 => Some((6, 1, tier2)),                                   // Instant Health
            6 => Some((16, if extended { 9600 } else { 3600 }, false)), // Night Vision
            8 => Some((18, if extended { 4800 } else { 1800 }, false)), // Weakness
            9 => Some((
                5,
                if tier2 {
                    1800
                } else if extended {
                    9600
                } else {
                    3600
                },
                tier2,
            )), // Strength
            10 => Some((2, if extended { 4800 } else { 1800 }, false)), // Slowness
            11 => Some((
                8,
                if tier2 {
                    1800
                } else if extended {
                    9600
                } else {
                    3600
                },
                tier2,
            )), // Jump Boost
            12 => Some((7, 1, tier2)),                                  // Instant Damage
            13 => Some((13, if extended { 9600 } else { 3600 }, false)), // Water Breathing
            14 => Some((14, if extended { 9600 } else { 3600 }, false)), // Invisibility
            _ => None,
        };
        if let Some((eff_id, base_ticks, has_t2)) = potion_spec {
            let eff_ticks =
                if base_ticks > 20 && is_splash { ((base_ticks as f64) * 0.75 + 0.5) as i32 } else { base_ticks };
            resolved_effects.push((eff_id, if has_t2 { 1 } else { 0 }, eff_ticks));
        }
    }

    if !resolved_effects.is_empty() {
        let mut potion_attrs: Vec<(&'static str, f64, i32)> = Vec::new();
        for (eff_id, amp, dur) in resolved_effects {
            if let Some(attr) = potion_attribute_modifier(eff_id, amp) {
                potion_attrs.push(attr);
            }
            let (name, is_bad) = potion_effect_name_and_bad(eff_id);
            let col = if is_bad { "§c" } else { "§7" };
            let amp_str = format_potion_amplifier(amp);
            if matches!(eff_id, 6 | 7) || dur <= 20 {
                lines.push(format!("{col}{name}{amp_str}"));
            } else {
                let mmss = format_ticks_mmss(dur);
                lines.push(format!("{col}{name}{amp_str} ({mmss})"));
            }
        }
        if !potion_attrs.is_empty() {
            lines.push(String::new());
            lines.push("§5When Applied:".to_owned());
            for (label, amount, op) in potion_attrs {
                if let Some(attr_line) = format_attribute_modifier_line(label, amount, op) {
                    lines.push(attr_line);
                }
            }
        }
    } else if has_custom_effects || stack.damage != 0 {
        lines.push("§7No Effects".to_owned());
    }
}
