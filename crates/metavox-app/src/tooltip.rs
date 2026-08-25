//! MC-style item tooltips — `ItemStack.getTooltipLines` +
//! `AbstractContainerScreen.renderTooltip`.

use egui::{Color32, Pos2, Rect, Stroke};
use metavox_core::item::{ItemRegistry, ItemStack};

const FONT_SIZE: f32 = 11.0;
/// MC tooltip background 0xF0100010.
const TOOLTIP_BG: Color32 = Color32::from_rgba_premultiplied(16, 0, 16, 240);
/// MC tooltip border corners (0x505000FF / 0x5028007F blend simplified).
const TOOLTIP_BORDER: Color32 = Color32::from_rgba_premultiplied(40, 0, 127, 160);

const NAME_COLOR: Color32 = Color32::WHITE;
const GRAY: Color32 = Color32::from_rgb(170, 170, 170);
const DARK_GRAY: Color32 = Color32::from_rgb(85, 85, 85);
const PURPLE: Color32 = Color32::from_rgb(255, 85, 255);
/// MC attribute modifier values render in ChatFormatting.BLUE.
const BLUE: Color32 = Color32::from_rgb(85, 85, 255);
const AQUA: Color32 = Color32::from_rgb(85, 255, 255);

pub struct TooltipLine {
    pub text: String,
    pub color: Color32,
}

/// Build the tooltip lines for a stack (MC `getTooltipLines` ordering:
/// name, unbreakable, lore, durability, attributes, enchantments).
pub fn tooltip_lines(stack: &ItemStack, registry: &ItemRegistry) -> Vec<TooltipLine> {
    let props = registry.get(&stack.item);
    let mut lines = Vec::new();

    // 1. Display name (custom name component wins).
    let name = stack
        .components
        .get_str(metavox_core::component::ComponentType::CustomName)
        .map(|s| s.to_string())
        .or_else(|| props.map(|p| p.name.clone()))
        .unwrap_or_else(|| title_case(stack.item.path()));
    lines.push(TooltipLine { text: name, color: NAME_COLOR });

    // 2. Unbreakable (MC shows it when show_in_tooltip).
    if let Some(metavox_core::component::ComponentValue::Unbreakable { show_in_tooltip }) =
        stack.components.get(metavox_core::component::ComponentType::Unbreakable)
    {
        if *show_in_tooltip {
            lines.push(TooltipLine { text: "Unbreakable".into(), color: BLUE });
        }
    }

    // 3. Lore lines.
    if let Some(lore) = stack.components.lore() {
        for line in lore {
            lines.push(TooltipLine { text: line.clone(), color: PURPLE });
        }
    }

    // 4. Durability (MC: green → red gradient by remaining fraction).
    // Component override first, then the item type's base durability.
    let comp_max = stack.max_damage();
    let max_damage = if comp_max > 0 {
        comp_max
    } else {
        props.map(|p| p.durability as i32).unwrap_or(0)
    };
    if max_damage > 0 {
        let remaining = (max_damage - stack.component_damage()).max(0);
        let frac = remaining as f32 / max_damage as f32;
        let r = (255.0 * (1.0 - frac)) as u8;
        let g = (255.0 * frac) as u8;
        lines.push(TooltipLine {
            text: format!("Durability: {} / {}", remaining, max_damage),
            color: Color32::from_rgb(r, g, 0),
        });
    }

    // 5. Attributes — weapons/tools and armor (MC attribute modifiers).
    if let Some(p) = props {
        if p.is_tool || p.attack_damage != 1.0 || p.attack_speed != 4.0 {
            lines.push(TooltipLine { text: "When in Main Hand:".into(), color: DARK_GRAY });
            if p.attack_damage != 1.0 {
                lines.push(TooltipLine {
                    text: format!(" {} Attack Damage", fmt_num(p.attack_damage)),
                    color: BLUE,
                });
            }
            if p.attack_speed != 4.0 {
                lines.push(TooltipLine {
                    text: format!(" {} Attack Speed", fmt_num(p.attack_speed)),
                    color: BLUE,
                });
            }
        }
        if let Some(slot) = p.armor_slot {
            let where_ = match slot {
                metavox_core::item::ArmorSlot::Helmet => "When on Head:",
                metavox_core::item::ArmorSlot::Chestplate => "When on Body:",
                metavox_core::item::ArmorSlot::Leggings => "When on Legs:",
                metavox_core::item::ArmorSlot::Boots => "When on Feet:",
            };
            lines.push(TooltipLine { text: where_.into(), color: DARK_GRAY });
            if p.armor > 0 {
                lines.push(TooltipLine { text: format!(" +{} Armor", p.armor), color: BLUE });
            }
            if p.armor_toughness > 0.0 {
                lines.push(TooltipLine {
                    text: format!(" +{} Armor Toughness", fmt_num(p.armor_toughness)),
                    color: BLUE,
                });
            }
            if p.knockback_resistance > 0.0 {
                lines.push(TooltipLine {
                    text: format!(" +{} Knockback Resistance", fmt_num(p.knockback_resistance)),
                    color: BLUE,
                });
            }
        }
    }

    // 6. Enchantments.
    if let Some(ench) = stack.components.enchantments() {
        if ench.show_in_tooltip {
            let mut entries: Vec<_> = ench.enchantments.iter().collect();
            entries.sort();
            for (id, level) in entries {
                lines.push(TooltipLine {
                    text: format!("{} {}", title_case(id.strip_prefix("minecraft:").unwrap_or(id)), roman(*level)),
                    color: GRAY,
                });
            }
        }
    }

    lines
}

/// Draw an MC-style tooltip box near the pointer.
pub fn draw_tooltip(ctx: &egui::Context, lines: &[TooltipLine], pointer: Pos2) {
    if lines.is_empty() {
        return;
    }
    let font = egui::FontId::proportional(FONT_SIZE);
    let (widths, row_h) = ctx.fonts(|f| {
        let widths: Vec<f32> = lines
            .iter()
            .map(|l| f.layout_no_wrap(l.text.clone(), font.clone(), l.color).size().x)
            .collect();
        (widths, f.row_height(&font))
    });
    let w = widths.iter().copied().fold(0.0f32, f32::max) + 8.0;
    let h = row_h * lines.len() as f32 + 6.0;

    // MC places the tooltip 12px from the cursor and flips at edges.
    let screen = ctx.screen_rect();
    let mut min = Pos2::new(pointer.x + 12.0, pointer.y + 12.0);
    if min.x + w > screen.max.x {
        min.x = pointer.x - w - 12.0;
    }
    if min.y + h > screen.max.y {
        min.y = pointer.y - h - 12.0;
    }
    min.x = min.x.max(screen.min.x);
    min.y = min.y.max(screen.min.y);

    let rect = Rect::from_min_size(min, egui::vec2(w, h));
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Tooltip,
        egui::Id::new("mc_tooltip"),
    ));
    painter.rect_filled(rect, 0.0, TOOLTIP_BG);
    painter.rect_stroke(rect, 0.0, Stroke::new(1.0f32, TOOLTIP_BORDER));
    for (i, line) in lines.iter().enumerate() {
        painter.text(
            Pos2::new(min.x + 4.0, min.y + 3.0 + row_h * (i as f32 + 0.5)),
            egui::Align2::LEFT_CENTER,
            line.text.clone(),
            font.clone(),
            line.color,
        );
    }
}

/// Format an attribute number the way MC does (integer when whole).
fn fmt_num(v: f32) -> String {
    if v.fract() == 0.0 {
        format!("{}", v as i32)
    } else {
        format!("{:.1}", v)
    }
}

/// Title-case a snake_case id (`fire_protection` → `Fire Protection`).
fn title_case(id: &str) -> String {
    id.split('_')
        .map(|word| {
            let mut c = word.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Roman numeral for enchantment levels (MC `Enchantment.getFullname`).
fn roman(level: i32) -> String {
    match level {
        1 => "I".into(),
        2 => "II".into(),
        3 => "III".into(),
        4 => "IV".into(),
        5 => "V".into(),
        6 => "VI".into(),
        7 => "VII".into(),
        8 => "VIII".into(),
        9 => "IX".into(),
        10 => "X".into(),
        n => n.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use metavox_core::item::ItemId;

    fn registry() -> ItemRegistry {
        ItemRegistry::new()
    }

    #[test]
    fn name_from_registry() {
        let reg = registry();
        let stack = ItemStack::new(ItemId::new("minecraft:diamond_sword"), 1);
        let lines = tooltip_lines(&stack, &reg);
        assert!(lines[0].text.contains("Sword"));
    }

    #[test]
    fn sword_shows_attack_attributes() {
        let reg = registry();
        let stack = ItemStack::new(ItemId::new("minecraft:diamond_sword"), 1);
        let texts: Vec<String> = tooltip_lines(&stack, &reg).into_iter().map(|l| l.text).collect();
        assert!(texts.iter().any(|t| t == "When in Main Hand:"));
        assert!(texts.iter().any(|t| t.contains("Attack Damage")));
        assert!(texts.iter().any(|t| t.contains("Attack Speed")));
    }

    #[test]
    fn armor_shows_armor_attributes() {
        let reg = registry();
        let stack = ItemStack::new(ItemId::new("minecraft:iron_chestplate"), 1);
        let texts: Vec<String> = tooltip_lines(&stack, &reg).into_iter().map(|l| l.text).collect();
        assert!(texts.iter().any(|t| t == "When on Body:"));
        assert!(texts.iter().any(|t| t.contains("Armor")));
    }

    #[test]
    fn durability_line_for_tools() {
        let reg = registry();
        let mut stack = ItemStack::new(ItemId::new("minecraft:iron_pickaxe"), 1);
        stack.set_damage(100);
        let texts: Vec<String> = tooltip_lines(&stack, &reg).into_iter().map(|l| l.text).collect();
        assert!(texts.iter().any(|t| t.starts_with("Durability:")));
    }

    #[test]
    fn enchantment_lines_with_roman() {
        let reg = registry();
        let mut stack = ItemStack::new(ItemId::new("minecraft:diamond_sword"), 1);
        let mut ench = metavox_core::component::EnchantmentsComponent {
            enchantments: std::collections::HashMap::new(),
            show_in_tooltip: true,
        };
        ench.enchantments.insert("minecraft:sharpness".into(), 3);
        stack.components.set(
            metavox_core::component::ComponentType::Enchantments,
            metavox_core::component::ComponentValue::Enchantments(ench),
        );
        let texts: Vec<String> = tooltip_lines(&stack, &reg).into_iter().map(|l| l.text).collect();
        assert!(texts.iter().any(|t| t == "Sharpness III"));
    }

    #[test]
    fn custom_name_overrides() {
        let reg = registry();
        let mut stack = ItemStack::new(ItemId::new("minecraft:stick"), 1);
        stack.components.set(
            metavox_core::component::ComponentType::CustomName,
            metavox_core::component::ComponentValue::Str("Excalibur".into()),
        );
        let lines = tooltip_lines(&stack, &reg);
        assert_eq!(lines[0].text, "Excalibur");
    }

    #[test]
    fn roman_numerals() {
        assert_eq!(roman(1), "I");
        assert_eq!(roman(4), "IV");
        assert_eq!(roman(10), "X");
        assert_eq!(roman(11), "11");
    }

    #[test]
    fn title_case_snake() {
        assert_eq!(title_case("fire_protection"), "Fire Protection");
    }
}
