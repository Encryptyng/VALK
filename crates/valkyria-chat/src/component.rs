//! Minecraft 1.8.9 JSON chat component and legacy `§` formatting code parser.
//!
//! Faithfully implements `IChatComponent.Serializer`, `ChatComponentText`,
//! `ChatComponentTranslation`, `ChatComponentScore`, `ChatStyle`,
//! `EnumChatFormatting`, and `StringTranslate` from vanilla 1.8.9.

#[cfg(test)]
use std::collections::HashMap;

use serde_json::Value;

use crate::formatting::{ChatColor, StyledSpan, TextStyle};
use crate::scoreboard::Scoreboard;

/// The Minecraft legacy formatting code prefix (`§`, U+00A7).
pub const SECTION_SIGN: char = '\u{00A7}';

/// Parses a vanilla 1.8.9 `.lang` file (such as `assets/minecraft/lang/en_US.lang`)
/// into a `HashMap<String, String>` matching `net.minecraft.util.StringTranslate`.
///
/// Follows exact vanilla 1.8.9 `StringTranslate` rules:
/// - Empty lines and lines starting with `#` are ignored.
/// - Each remaining line is split on the first `=` into `(key, value)`.
/// - Numeric `printf` format specifiers matching `%(\d+\$)?[\d\.]*[df]` are normalized
///   to `%s` / `%<n>$s` so `ChatComponentTranslation` can expand them uniformly.
#[cfg(test)]
pub(crate) fn parse_lang_file(contents: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for raw_line in contents.lines() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            map.insert(key.to_owned(), normalize_numeric_format_specifiers(value));
        }
    }
    map
}

#[cfg(test)]
fn normalize_numeric_format_specifiers(value: &str) -> String {
    let bytes = value.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0;
    let mut chunk_start = 0;

    while i < len {
        if bytes[i] != b'%' {
            i += 1;
            continue;
        }

        // Leave literal `%%` untouched.
        if i + 1 < len && bytes[i + 1] == b'%' {
            i += 2;
            continue;
        }

        let mut cursor = i + 1;
        let digits_start = cursor;
        while cursor < len && bytes[cursor].is_ascii_digit() {
            cursor += 1;
        }

        let positional = if cursor > digits_start && cursor < len && bytes[cursor] == b'$' {
            let prefix = &value[digits_start..=cursor];
            cursor += 1;
            prefix
        } else {
            cursor = i + 1;
            ""
        };

        while cursor < len && (bytes[cursor].is_ascii_digit() || bytes[cursor] == b'.') {
            cursor += 1;
        }

        if cursor < len && (bytes[cursor] == b'd' || bytes[cursor] == b'f') {
            out.push_str(&value[chunk_start..i]);
            out.push('%');
            out.push_str(positional);
            out.push('s');
            i = cursor + 1;
            chunk_start = i;
        } else {
            i += 1;
        }
    }

    if chunk_start < len {
        out.push_str(&value[chunk_start..]);
    }
    out
}

/// Parses a 1.8.9 JSON chat component into a flat list of [`StyledSpan`]s.
///
/// Supports:
/// - Plain JSON strings, numbers, and booleans
/// - JSON arrays (`[root, sibling1, sibling2, ...]`, where siblings inherit from `root`)
/// - Objects with `"text"`, `"translate"` (with `%s` / `%1$s` / `%2$s` / `%%` substitution from `"with"`),
///   `"score"`, `"selector"`, and `"extra"` children
/// - Full style inheritance (`color`, `bold`, `italic`, `underlined`, `strikethrough`, `obfuscated`)
/// - Inline legacy `§` formatting codes embedded inside text strings
///
/// If `input` is not valid JSON, falls back gracefully to [`parse_legacy_codes`].
pub fn parse_chat_json(input: &str) -> Vec<StyledSpan> {
    parse_chat_json_with_context(input, None, None)
}

/// Like [`parse_chat_json`], but resolves `"translate"` keys through a custom lookup closure.
///
/// If `lookup(key)` returns `None`, falls back to [`default_translation`], and if still
/// unresolved uses `key` itself as the format string (matching `StatCollector.translateToLocal`).
#[cfg(test)]
pub(crate) fn parse_chat_json_with_translations<'a, F>(input: &str, lookup: F) -> Vec<StyledSpan>
where
    F: Fn(&str) -> Option<&'a str>,
{
    parse_chat_json_with_context(input, Some(&lookup), None)
}

/// Like [`parse_chat_json`], accepting an optional trait-object translation lookup closure
/// (`Option<&dyn Fn(&str) -> Option<&str>>`).
#[cfg(test)]
pub(crate) fn parse_chat_json_with_lookup<'a>(
    input: &str,
    lookup: Option<&dyn Fn(&str) -> Option<&'a str>>,
) -> Vec<StyledSpan> {
    parse_chat_json_with_context(input, lookup, None)
}

/// Like [`parse_chat_json`], resolving `"translate"` keys against a `HashMap<String, String>`
/// (for example, loaded from vanilla `en_US.lang` via [`parse_lang_file`]).
///
/// Falls back to [`default_translation`] and then to the raw translation key when absent.
#[cfg(test)]
pub(crate) fn parse_chat_json_with_map(
    input: &str,
    translations: &HashMap<String, String>,
) -> Vec<StyledSpan> {
    let lookup = |key: &str| translations.get(key).map(String::as_str);
    parse_chat_json_with_context(input, Some(&lookup), None)
}

/// Parses a 1.8.9 JSON chat component with both an optional translation lookup closure and an
/// optional [`Scoreboard`] for resolving `"score"` components whose `"value"` is absent or empty
/// (matching `ChatComponentScore.getUnformattedTextForChat`).
pub fn parse_chat_json_with_context<'a>(
    input: &str,
    lookup: Option<&dyn Fn(&str) -> Option<&'a str>>,
    scoreboard: Option<&Scoreboard>,
) -> Vec<StyledSpan> {
    let value: Value = match serde_json::from_str(input) {
        Ok(v) => v,
        Err(_) => return parse_legacy_codes(input),
    };

    let mut out = Vec::new();
    flatten_value(&value, TextStyle::plain(), lookup, scoreboard, &mut out);
    out
}

/// Parses a string containing legacy `§` formatting codes into [`StyledSpan`]s,
/// starting from [`TextStyle::plain()`].
pub fn parse_legacy_codes(input: &str) -> Vec<StyledSpan> {
    let mut out = Vec::new();
    append_legacy_text(input, TextStyle::plain(), &mut out);
    out
}

/// Strips all valid 1.8.9 legacy formatting codes (`§[0-9a-fA-Fk-oK-OrR]`) from `input`.
///
/// Matches `EnumChatFormatting.getTextWithoutFormattingCodes(String)`.
pub fn strip_formatting(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        if c == SECTION_SIGN {
            if let Some(&next) = chars.peek() {
                if TextStyle::is_valid_legacy_code(next) {
                    chars.next();
                    continue;
                }
            }
        }
        out.push(c);
    }

    out
}

/// Concatenates all text in a slice of [`StyledSpan`]s into a plain string.
pub fn spans_to_plain_text(spans: &[StyledSpan]) -> String {
    let total_len: usize = spans.iter().map(|s| s.text.len()).sum();
    let mut out = String::with_capacity(total_len);
    for span in spans {
        out.push_str(&span.text);
    }
    out
}

/// Serializes a slice of [`StyledSpan`]s back into an exact vanilla 1.8.9 `§`-formatted string.
///
/// Preserves:
/// - All 16 [`ChatColor`] codes (`§0`–`§f`)
/// - All 5 formatting styles (`§k` obfuscated, `§l` bold, `§m` strikethrough, `§n` underlined,
///   `§o` italic)
/// - Clean `§r` resets whenever a span drops an active style flag or switches color
///
/// Round-trips losslessly through [`parse_legacy_codes`].
pub fn spans_to_legacy_formatted(spans: &[StyledSpan]) -> String {
    let total_len: usize = spans.iter().map(|s| s.text.len() + 6).sum();
    let mut out = String::with_capacity(total_len);
    let mut active = TextStyle::plain();

    for span in spans {
        if span.text.is_empty() {
            continue;
        }
        let target = span.style;
        if target != active {
            let dropped_style = (active.obfuscated && !target.obfuscated)
                || (active.bold && !target.bold)
                || (active.strikethrough && !target.strikethrough)
                || (active.underlined && !target.underlined)
                || (active.italic && !target.italic);
            let switched_color = target.color != active.color;

            if !active.is_plain() && (dropped_style || switched_color) {
                out.push(SECTION_SIGN);
                out.push('r');
                active = TextStyle::plain();
            }

            if target.color != active.color {
                out.push(SECTION_SIGN);
                out.push(target.color.code());
                // Vanilla 1.8.9 color codes reset formatting flags as well.
                active = TextStyle::with_color(target.color);
            }

            if target.obfuscated && !active.obfuscated {
                out.push(SECTION_SIGN);
                out.push('k');
                active.obfuscated = true;
            }
            if target.bold && !active.bold {
                out.push(SECTION_SIGN);
                out.push('l');
                active.bold = true;
            }
            if target.strikethrough && !active.strikethrough {
                out.push(SECTION_SIGN);
                out.push('m');
                active.strikethrough = true;
            }
            if target.underlined && !active.underlined {
                out.push(SECTION_SIGN);
                out.push('n');
                active.underlined = true;
            }
            if target.italic && !active.italic {
                out.push(SECTION_SIGN);
                out.push('o');
                active.italic = true;
            }
        }

        out.push_str(&span.text);
    }

    out
}

/// Built-in table of common vanilla 1.8.9 `en_US.lang` chat translation formats.
pub fn default_translation(key: &str) -> Option<&'static str> {
    match key {
        "chat.type.text" => Some("<%s> %s"),
        "chat.type.announcement" => Some("[%s] %s"),
        "chat.type.emote" => Some("* %s %s"),
        "chat.type.admin" => Some("[%s: %s]"),
        "chat.type.achievement" => Some("%s has just earned the achievement %s"),
        "chat.type.achievement.taken" => Some("%s has lost the achievement %s"),
        "chat.square_brackets" => Some("[%s]"),
        "chat.stream.text" => Some("(%s) <%s> %s"),
        "chat.stream.emote" => Some("(%s) * %s %s"),
        "chat.cannotSend" => Some("Cannot send chat message"),
        "screenshot.success" => Some("Saved screenshot as %s"),
        "screenshot.failure" => Some("Couldn't save screenshot: %s"),
        "stats.tooltip.type.achievement" => Some("Achievement"),
        "stats.tooltip.type.statistic" => Some("Statistic"),
        "commands.message.display.incoming" => Some("%s whispers to you: %s"),
        "commands.message.display.outgoing" => Some("You whisper to %s: %s"),
        "commands.generic.exception" => {
            Some("An unknown error occurred while attempting to perform this command")
        }
        "commands.generic.permission" => {
            Some("You do not have permission to use this command")
        }
        "commands.generic.syntax" => Some("Invalid command syntax"),
        "commands.generic.player.notFound" => Some("That player cannot be found"),
        "commands.generic.entity.notFound" => Some("That entity cannot be found"),
        "commands.generic.notFound" => {
            Some("Unknown command. Try /help for a list of commands")
        }
        "commands.generic.parameter.invalid" => Some("'%s' is not a valid parameter"),
        "commands.generic.num.invalid" => Some("'%s' is not a valid number"),
        "commands.generic.boolean.invalid" => Some("'%s' is not true or false"),
        "commands.generic.num.tooSmall" => {
            Some("The number you have entered (%s) is too small, it must be at least %s")
        }
        "commands.generic.num.tooBig" => {
            Some("The number you have entered (%s) is too big, it must be at most %s")
        }
        "commands.generic.double.tooSmall" => {
            Some("The number you have entered (%s) is too small, it must be at least %s")
        }
        "commands.generic.double.tooBig" => {
            Some("The number you have entered (%s) is too big, it must be at most %s")
        }
        "commands.generic.usage" => Some("Usage: %s"),
        "multiplayer.player.joined" => Some("%s joined the game"),
        "multiplayer.player.joined.renamed" => Some("%s (formerly known as %s) joined the game"),
        "multiplayer.player.left" => Some("%s left the game"),
        "gameMode.survival" => Some("Survival Mode"),
        "gameMode.creative" => Some("Creative Mode"),
        "gameMode.adventure" => Some("Adventure Mode"),
        "gameMode.spectator" => Some("Spectator Mode"),
        "gameMode.hardcore" => Some("Hardcore Mode!"),
        "gameMode.changed" => Some("Your game mode has been updated"),
        "tile.bed.occupied" => Some("This bed is occupied"),
        "tile.bed.noSleep" => Some("You can only sleep at night"),
        "tile.bed.notSafe" => Some("You may not rest now, there are monsters nearby"),
        "tile.bed.notValid" => Some("Your home bed was missing or obstructed"),
        "disconnect.genericReason" => Some("%s"),
        "disconnect.disconnected" => Some("Disconnected by Server"),
        "disconnect.lost" => Some("Connection Lost"),
        "disconnect.kicked" => Some("Was kicked from the game"),
        "disconnect.timeout" => Some("Timed out"),
        "disconnect.closed" => Some("Connection closed"),
        "disconnect.loginFailed" => Some("Failed to login"),
        "disconnect.loginFailedInfo" => Some("Failed to login: %s"),
        "disconnect.quitting" => Some("Quitting"),
        "disconnect.endOfStream" => Some("End of stream"),
        "disconnect.overflow" => Some("Buffer overflow"),
        "disconnect.spam" => Some("Kicked for spamming"),
        "death.attack.generic" => Some("%1$s died"),
        "death.attack.lightningBolt" => Some("%1$s was struck by lightning"),
        "death.attack.player" => Some("%1$s was slain by %2$s"),
        "death.attack.player.item" => Some("%1$s was slain by %2$s using %3$s"),
        "death.attack.mob" => Some("%1$s was slain by %2$s"),
        "death.attack.arrow" => Some("%1$s was shot by %2$s"),
        "death.attack.arrow.item" => Some("%1$s was shot by %2$s using %3$s"),
        "death.attack.fireball" => Some("%1$s was fireballed by %2$s"),
        "death.attack.fireball.item" => Some("%1$s was fireballed by %2$s using %3$s"),
        "death.attack.thrown" => Some("%1$s was pummeled by %2$s"),
        "death.attack.thrown.item" => Some("%1$s was pummeled by %2$s using %3$s"),
        "death.attack.outOfWorld" => Some("%1$s fell out of the world"),
        "death.attack.fall" => Some("%1$s hit the ground too hard"),
        "death.attack.drown" => Some("%1$s drowned"),
        "death.attack.drown.player" => Some("%1$s drowned whilst trying to escape %2$s"),
        "death.attack.lava" => Some("%1$s tried to swim in lava"),
        "death.attack.lava.player" => Some("%1$s tried to swim in lava to escape %2$s"),
        "death.attack.inFire" => Some("%1$s went up in flames"),
        "death.attack.inFire.player" => Some("%1$s walked into fire whilst fighting %2$s"),
        "death.attack.onFire" => Some("%1$s burned to death"),
        "death.attack.onFire.player" => Some("%1$s was burnt to a crisp whilst fighting %2$s"),
        "death.attack.explosion" => Some("%1$s blew up"),
        "death.attack.explosion.player" => Some("%1$s was blown up by %2$s"),
        "death.attack.magic" => Some("%1$s was killed by magic"),
        "death.attack.indirectMagic" => Some("%1$s was killed by %2$s using magic"),
        "death.attack.indirectMagic.item" => Some("%1$s was killed by %2$s using %3$s"),
        "death.attack.starve" => Some("%1$s starved to death"),
        "death.attack.cactus" => Some("%1$s was pricked to death"),
        "death.attack.cactus.player" => Some("%1$s walked into a cactus whilst trying to escape %2$s"),
        "death.attack.inWall" => Some("%1$s suffocated in a wall"),
        "death.attack.anvil" => Some("%1$s was squashed by a falling anvil"),
        "death.attack.fallingBlock" => Some("%1$s was squashed by a falling block"),
        "death.attack.wither" => Some("%1$s withered away"),
        "death.attack.thorns" => Some("%1$s was killed trying to hurt %2$s"),
        "death.fell.accident.ladder" => Some("%1$s fell off a ladder"),
        "death.fell.accident.vines" => Some("%1$s fell off some vines"),
        "death.fell.accident.water" => Some("%1$s fell out of the water"),
        "death.fell.accident.generic" => Some("%1$s fell from a high place"),
        "death.fell.killer" => Some("%1$s was doomed to fall"),
        "death.fell.assist" => Some("%1$s was doomed to fall by %2$s"),
        "death.fell.assist.item" => Some("%1$s was doomed to fall by %2$s using %3$s"),
        "death.fell.finish" => Some("%1$s fell too far and was finished by %2$s"),
        "death.fell.finish.item" => Some("%1$s fell too far and was finished by %2$s using %3$s"),
        // Exact vanilla 1.8.9 `en_US.lang` container titles (`S2D OpenWindow`)
        "container.inventory" => Some("Inventory"),
        "container.hopper" => Some("Item Hopper"),
        "container.crafting" => Some("Crafting"),
        "container.dispenser" => Some("Dispenser"),
        "container.dropper" => Some("Dropper"),
        "container.furnace" => Some("Furnace"),
        "container.enchant" => Some("Enchant"),
        "container.repair" => Some("Repair & Name"),
        "container.repair.cost" => Some("Enchantment Cost: %1$s"),
        "container.repair.expensive" => Some("Too Expensive!"),
        "container.creative" => Some("Item Selection"),
        "container.brewing" => Some("Brewing Stand"),
        "container.chest" => Some("Chest"),
        "container.chestDouble" => Some("Large Chest"),
        "container.minecart" => Some("Minecart with Chest"),
        "container.enderchest" => Some("Ender Chest"),
        "container.beacon" => Some("Beacon"),
        // Exact vanilla 1.8.9 `en_US.lang` Villager career & Horse / mob entity titles
        "entity.Villager.name" => Some("Villager"),
        "entity.Villager.farmer" => Some("Farmer"),
        "entity.Villager.fisherman" => Some("Fisherman"),
        "entity.Villager.shepherd" => Some("Shepherd"),
        "entity.Villager.fletcher" => Some("Fletcher"),
        "entity.Villager.librarian" => Some("Librarian"),
        "entity.Villager.cleric" => Some("Cleric"),
        "entity.Villager.armor" => Some("Armorer"),
        "entity.Villager.weapon" => Some("Weapon Smith"),
        "entity.Villager.tool" => Some("Tool Smith"),
        "entity.Villager.butcher" => Some("Butcher"),
        "entity.Villager.leather" => Some("Leatherworker"),
        "entity.horse.name" => Some("Horse"),
        "entity.donkey.name" => Some("Donkey"),
        "entity.mule.name" => Some("Mule"),
        "entity.zombiehorse.name" => Some("Zombie Horse"),
        "entity.skeletonhorse.name" => Some("Skeleton Horse"),
        "entity.MinecartChest.name" => Some("Minecart with Chest"),
        "entity.MinecartHopper.name" => Some("Minecart with Hopper"),
        "entity.Creeper.name" => Some("Creeper"),
        "entity.Skeleton.name" => Some("Skeleton"),
        "entity.Spider.name" => Some("Spider"),
        "entity.Giant.name" => Some("Giant"),
        "entity.Zombie.name" => Some("Zombie"),
        "entity.Slime.name" => Some("Slime"),
        "entity.Ghast.name" => Some("Ghast"),
        "entity.PigZombie.name" => Some("Zombie Pigman"),
        "entity.Enderman.name" => Some("Enderman"),
        "entity.CaveSpider.name" => Some("Cave Spider"),
        "entity.Silverfish.name" => Some("Silverfish"),
        "entity.Blaze.name" => Some("Blaze"),
        "entity.LavaSlime.name" => Some("Magma Cube"),
        "entity.EnderDragon.name" => Some("Ender Dragon"),
        "entity.WitherBoss.name" => Some("Wither"),
        "entity.Bat.name" => Some("Bat"),
        "entity.Witch.name" => Some("Witch"),
        "entity.Endermite.name" => Some("Endermite"),
        "entity.Guardian.name" => Some("Guardian"),
        "entity.Pig.name" => Some("Pig"),
        "entity.Sheep.name" => Some("Sheep"),
        "entity.Cow.name" => Some("Cow"),
        "entity.Chicken.name" => Some("Chicken"),
        "entity.Squid.name" => Some("Squid"),
        "entity.Wolf.name" => Some("Wolf"),
        "entity.MushroomCow.name" => Some("Mooshroom"),
        "entity.SnowMan.name" => Some("Snow Golem"),
        "entity.Ozelot.name" => Some("Ocelot"),
        "entity.Cat.name" => Some("Cat"),
        "entity.VillagerGolem.name" => Some("Iron Golem"),
        "entity.Rabbit.name" => Some("Rabbit"),
        "entity.KillerBunny.name" => Some("The Killer Bunny"),
        _ => None,
    }
}

fn push_span(out: &mut Vec<StyledSpan>, text: &str, style: TextStyle) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = out.last_mut() {
        if last.style == style {
            last.text.push_str(text);
            return;
        }
    }
    out.push(StyledSpan {
        text: text.to_owned(),
        style,
    });
}

fn append_legacy_text(input: &str, initial_style: TextStyle, out: &mut Vec<StyledSpan>) {
    let mut style = initial_style;
    let mut buf = String::new();
    let mut chars = input.chars().peekable();

    while let Some(c) = chars.next() {
        if c == SECTION_SIGN {
            if let Some(&next) = chars.peek() {
                if TextStyle::is_valid_legacy_code(next) {
                    chars.next();
                    if !buf.is_empty() {
                        push_span(out, &buf, style);
                        buf.clear();
                    }
                    style.apply_legacy_code(next);
                    continue;
                }
            }
        }
        buf.push(c);
    }

    if !buf.is_empty() {
        push_span(out, &buf, style);
    }
}

fn json_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::String(s) if s.eq_ignore_ascii_case("true") => Some(true),
        Value::String(s) if s.eq_ignore_ascii_case("false") => Some(false),
        _ => None,
    }
}

fn json_as_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Resolves a JSON component object's style fields against its parent's resolved [`TextStyle`].
///
/// Mirrors `ChatStyle.java`: any unset field inherits from `parent`; any explicitly set
/// field overrides `parent` (including `"bold": false` turning off inherited bold, or
/// `"color": "reset"` resetting color to white without clearing inherited bold/italic/etc.).
fn resolve_object_style(obj: &serde_json::Map<String, Value>, parent: TextStyle) -> TextStyle {
    let mut style = parent;

    if let Some(color_str) = obj.get("color").and_then(Value::as_str) {
        let normalized: String = color_str
            .chars()
            .filter(|c| c.is_ascii_alphabetic())
            .map(|c| c.to_ascii_lowercase())
            .collect();
        if normalized == "reset" {
            style.color = ChatColor::White;
        } else if let Some(color) = ChatColor::from_name(color_str) {
            style.color = color;
        }
    }

    if let Some(b) = obj.get("bold").and_then(json_bool) {
        style.bold = b;
    }
    if let Some(b) = obj.get("italic").and_then(json_bool) {
        style.italic = b;
    }
    if let Some(b) = obj.get("underlined").and_then(json_bool) {
        style.underlined = b;
    }
    if let Some(b) = obj.get("strikethrough").and_then(json_bool) {
        style.strikethrough = b;
    }
    if let Some(b) = obj.get("obfuscated").and_then(json_bool) {
        style.obfuscated = b;
    }

    style
}

/// Resolves the root style of a JSON component value when it acts as the first element of
/// a JSON array (matching `IChatComponent.Serializer.deserialize`, including nested arrays).
fn resolve_root_style(value: &Value, parent: TextStyle) -> TextStyle {
    match value {
        Value::Object(obj) => resolve_object_style(obj, parent),
        Value::Array(items) => match items.first() {
            Some(first) => resolve_root_style(first, parent),
            None => parent,
        },
        _ => parent,
    }
}

fn flatten_value<'a>(
    value: &Value,
    parent_style: TextStyle,
    lookup: Option<&dyn Fn(&str) -> Option<&'a str>>,
    scoreboard: Option<&Scoreboard>,
    out: &mut Vec<StyledSpan>,
) {
    match value {
        Value::String(s) => append_legacy_text(s, parent_style, out),
        Value::Number(n) => append_legacy_text(&n.to_string(), parent_style, out),
        Value::Bool(b) => append_legacy_text(&b.to_string(), parent_style, out),
        Value::Null => {}
        Value::Array(items) => {
            // In 1.8.9 IChatComponent.Serializer, the first element becomes the root
            // component and all subsequent elements are appended as its siblings, inheriting
            // the first element's resolved style.
            let Some((first, rest)) = items.split_first() else {
                return;
            };
            let sibling_parent_style = resolve_root_style(first, parent_style);
            flatten_value(first, parent_style, lookup, scoreboard, out);
            for item in rest {
                flatten_value(item, sibling_parent_style, lookup, scoreboard, out);
            }
        }
        Value::Object(obj) => {
            let style = resolve_object_style(obj, parent_style);

            if let Some(text) = obj.get("text").and_then(json_as_string) {
                append_legacy_text(&text, style, out);
            } else if let Some(key) = obj.get("translate").and_then(Value::as_str) {
                let format_str = lookup
                    .and_then(|f| f(key))
                    .or_else(|| default_translation(key))
                    .unwrap_or(key);
                let args: &[Value] = obj
                    .get("with")
                    .and_then(Value::as_array)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                flatten_translation(format_str, args, style, lookup, scoreboard, out);
            } else if let Some(score_obj) = obj.get("score").and_then(Value::as_object) {
                let explicit_val = score_obj
                    .get("value")
                    .and_then(json_as_string)
                    .filter(|s| !s.is_empty());

                if let Some(val) = explicit_val {
                    append_legacy_text(&val, style, out);
                } else if let (Some(sb), Some(name), Some(objective)) = (
                    scoreboard,
                    score_obj.get("name").and_then(Value::as_str),
                    score_obj.get("objective").and_then(Value::as_str),
                ) {
                    if let Some(points) = sb.get_score(name, objective) {
                        append_legacy_text(&points.to_string(), style, out);
                    }
                }
            } else if let Some(selector) = obj.get("selector").and_then(Value::as_str) {
                append_legacy_text(selector, style, out);
            }

            if let Some(extra) = obj.get("extra").and_then(Value::as_array) {
                for child in extra {
                    flatten_value(child, style, lookup, scoreboard, out);
                }
            }
        }
    }
}

/// Expands a 1.8.9 translation format string with `%s`, `%<n>$s`, and `%%` placeholders.
///
/// Mirrors `ChatComponentTranslation.initializeFromFormat(String)`:
/// - `%%` emits a literal `%`.
/// - `%s` consumes the next sequential argument from `args`.
/// - `%1$s`, `%2$s`, ... selects the 1-based positional argument without advancing the
///   sequential counter.
/// - Out-of-range argument indices are omitted (matching vanilla `var11 < this.formatArgs.length`).
/// - Substituted arguments inherit `style` as their parent style and are resolved recursively.
fn flatten_translation<'a>(
    format_str: &str,
    args: &[Value],
    style: TextStyle,
    lookup: Option<&dyn Fn(&str) -> Option<&'a str>>,
    scoreboard: Option<&Scoreboard>,
    out: &mut Vec<StyledSpan>,
) {
    let bytes = format_str.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut literal_start = 0;
    let mut next_seq_arg: usize = 0;

    while i < len {
        if bytes[i] != b'%' {
            i += 1;
            continue;
        }

        // Check for `%%`
        if i + 1 < len && bytes[i + 1] == b'%' {
            if i > literal_start {
                append_legacy_text(&format_str[literal_start..i], style, out);
            }
            push_span(out, "%", style);
            i += 2;
            literal_start = i;
            continue;
        }

        // Check for `%s` or `%<digits>$s`
        let mut cursor = i + 1;
        let digits_start = cursor;
        while cursor < len && bytes[cursor].is_ascii_digit() {
            cursor += 1;
        }
        let has_positional = cursor > digits_start && cursor < len && bytes[cursor] == b'$';
        let specifier_pos = if has_positional { cursor + 1 } else { i + 1 };

        if specifier_pos < len && bytes[specifier_pos] == b's' {
            if i > literal_start {
                append_legacy_text(&format_str[literal_start..i], style, out);
            }

            let arg_index = if has_positional {
                format_str[digits_start..cursor]
                    .parse::<usize>()
                    .ok()
                    .and_then(|n| n.checked_sub(1))
            } else {
                let idx = next_seq_arg;
                next_seq_arg += 1;
                Some(idx)
            };

            if let Some(idx) = arg_index {
                if let Some(arg_value) = args.get(idx) {
                    flatten_value(arg_value, style, lookup, scoreboard, out);
                }
            }

            i = specifier_pos + 1;
            literal_start = i;
        } else {
            // Not a supported placeholder; leave literal '%' untouched.
            i += 1;
        }
    }

    if literal_start < len {
        append_legacy_text(&format_str[literal_start..], style, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_to_legacy_formatted_preserves_colors_styles_and_clean_resets() {
        // Explicit bold=false override on child drops bold and switches Gold -> Aqua cleanly.
        let json_override =
            r#"{ "text": "Hi ", "color": "gold", "bold": true, "extra": [{"text": "World", "color": "aqua", "bold": false}] }"#;
        let spans_override = parse_chat_json(json_override);
        assert_eq!(spans_to_legacy_formatted(&spans_override), "§6§lHi §r§bWorld");
        assert_eq!(parse_legacy_codes(&spans_to_legacy_formatted(&spans_override)), spans_override);
        assert_eq!(spans_to_plain_text(&spans_override), "Hi World");

        // Vanilla 1.8.9 ChatStyle inheritance: child without explicit bold inherits bold=true.
        let json_inherited =
            r#"{ "text": "Hi ", "color": "gold", "bold": true, "extra": [{"text": "World", "color": "aqua"}] }"#;
        let spans_inherited = parse_chat_json(json_inherited);
        assert_eq!(
            spans_to_legacy_formatted(&spans_inherited),
            "§6§lHi §r§b§lWorld"
        );
        assert_eq!(
            parse_legacy_codes(&spans_to_legacy_formatted(&spans_inherited)),
            spans_inherited
        );

        // Plain sibling spans built via array/extra where second span is non-bold Aqua.
        let direct_spans = vec![
            StyledSpan::new(
                "Hi ",
                TextStyle {
                    color: ChatColor::Gold,
                    bold: true,
                    ..TextStyle::plain()
                },
            ),
            StyledSpan::new("World", TextStyle::with_color(ChatColor::Aqua)),
        ];
        assert_eq!(spans_to_legacy_formatted(&direct_spans), "§6§lHi §r§bWorld");
        assert_eq!(parse_legacy_codes("§6§lHi §r§bWorld"), direct_spans);
    }

    #[test]
    fn spans_to_legacy_formatted_all_16_colors_and_5_styles_roundtrip() {
        // Every single ChatColor §0..§f
        for color in ChatColor::ALL {
            let span = vec![StyledSpan::new("X", TextStyle::with_color(color))];
            let formatted = spans_to_legacy_formatted(&span);
            if color == ChatColor::White {
                assert_eq!(formatted, "X");
            } else {
                assert_eq!(formatted, format!("§{}X", color.code()));
            }
            assert_eq!(parse_legacy_codes(&formatted), span);
        }

        // All 5 styles together (§k §l §m §n §o) + reset back to plain white
        let all_styles = vec![
            StyledSpan::new(
                "Fancy",
                TextStyle {
                    color: ChatColor::DarkPurple,
                    obfuscated: true,
                    bold: true,
                    strikethrough: true,
                    underlined: true,
                    italic: true,
                },
            ),
            StyledSpan::plain(" Plain"),
        ];
        let formatted = spans_to_legacy_formatted(&all_styles);
        assert_eq!(formatted, "§5§k§l§m§n§oFancy§r Plain");
        assert_eq!(parse_legacy_codes(&formatted), all_styles);
    }

    #[test]
    fn spans_to_legacy_formatted_incremental_add_vs_drop_style_and_empty_spans() {
        // Adding a style on the same color does not emit redundant §r
        let add_style = vec![
            StyledSpan::new("Gold ", TextStyle::with_color(ChatColor::Gold)),
            StyledSpan::new(
                "Bold",
                TextStyle {
                    color: ChatColor::Gold,
                    bold: true,
                    ..TextStyle::plain()
                },
            ),
        ];
        assert_eq!(spans_to_legacy_formatted(&add_style), "§6Gold §lBold");
        assert_eq!(parse_legacy_codes("§6Gold §lBold"), add_style);

        // Dropping a style on the same color emits clean §r + color code
        let drop_style = vec![
            StyledSpan::new(
                "Bold ",
                TextStyle {
                    color: ChatColor::Gold,
                    bold: true,
                    ..TextStyle::plain()
                },
            ),
            StyledSpan::new("PlainGold", TextStyle::with_color(ChatColor::Gold)),
        ];
        assert_eq!(spans_to_legacy_formatted(&drop_style), "§6§lBold §r§6PlainGold");
        assert_eq!(parse_legacy_codes("§6§lBold §r§6PlainGold"), drop_style);

        // Empty slice and empty-text spans produce empty output cleanly
        assert_eq!(spans_to_legacy_formatted(&[]), "");
        assert_eq!(
            spans_to_legacy_formatted(&[StyledSpan::new("", TextStyle::with_color(ChatColor::Red))]),
            ""
        );
    }

    #[test]
    fn vanilla_container_and_entity_titles_translate_cleanly() {
        let cases = [
            (r#"{"translate":"container.chest"}"#, "Chest"),
            (r#"{"translate":"container.chestDouble"}"#, "Large Chest"),
            (r#"{"translate":"container.enderchest"}"#, "Ender Chest"),
            (r#"{"translate":"container.crafting"}"#, "Crafting"),
            (r#"{"translate":"container.furnace"}"#, "Furnace"),
            (r#"{"translate":"container.enchant"}"#, "Enchant"),
            (r#"{"translate":"container.repair"}"#, "Repair & Name"),
            (r#"{"translate":"container.brewing"}"#, "Brewing Stand"),
            (r#"{"translate":"container.dispenser"}"#, "Dispenser"),
            (r#"{"translate":"container.dropper"}"#, "Dropper"),
            (r#"{"translate":"container.hopper"}"#, "Item Hopper"),
            (r#"{"translate":"container.beacon"}"#, "Beacon"),
            (r#"{"translate":"entity.Villager.name"}"#, "Villager"),
            (r#"{"translate":"entity.Villager.librarian"}"#, "Librarian"),
            (r#"{"translate":"entity.horse.name"}"#, "Horse"),
            (r#"{"translate":"entity.donkey.name"}"#, "Donkey"),
        ];
        for (json, expected) in cases {
            assert_eq!(spans_to_plain_text(&parse_chat_json(json)), expected);
        }
    }
}
