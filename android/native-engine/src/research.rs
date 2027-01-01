//! Native Research Lab tech tree and stat multipliers for Social Wars units and defenses.
//!
//! Progression rules, prerequisites, resource/inventory costs, and effect multipliers are
//! defined here in the native engine so offline research timers, combat stats, and snapshots
//! stay deterministic across Android builds.

use crate::ResourceBundle;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Catalogue ID of the original Research Lab building in `config/main.json`.
pub const RESEARCH_LAB_DEFINITION_ID: i64 = 256;
/// Starter buildings that may host Tier-1 military calibrations before a dedicated Lab is built.
pub const COMMAND_CENTER_DEFINITION_ID: i64 = 26;
pub const ACADEMY_DEFINITION_ID: i64 = 30;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchTechDefinition {
    pub id: String,
    pub name: String,
    pub description: String,
    pub min_level: u16,
    pub requires_dedicated_lab: bool,
    pub prerequisite_ids: Vec<String>,
    pub duration_seconds: u64,
    pub cost: ResourceBundle,
    pub required_inventory: BTreeMap<i64, u32>,
    pub experience_reward: u64,
    pub unit_hp_bonus_pct: u32,
    pub unit_damage_bonus_pct: u32,
    pub unit_range_bonus: u16,
    pub unit_speed_bonus: u16,
    pub turret_damage_bonus_pct: u32,
    pub training_speed_bonus_pct: u32,
    #[serde(default)]
    pub collection_bonus_pct: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchJob {
    pub tech_id: String,
    pub started_at: u64,
    pub completes_at: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchBonusSummary {
    pub unit_hp_bonus_pct: u32,
    pub unit_damage_bonus_pct: u32,
    pub unit_range_bonus: u16,
    pub unit_speed_bonus: u16,
    pub turret_damage_bonus_pct: u32,
    pub training_speed_bonus_pct: u32,
    #[serde(default)]
    pub collection_bonus_pct: u32,
}

impl ResearchBonusSummary {
    pub fn scale_unit_hp(self, base: u32) -> u32 {
        scale_pct(base, self.unit_hp_bonus_pct)
    }

    pub fn scale_unit_damage(self, base: u32) -> u32 {
        if base == 0 {
            0
        } else {
            scale_pct(base, self.unit_damage_bonus_pct)
        }
    }

    pub fn scale_turret_damage(self, base: u32) -> u32 {
        if base == 0 {
            0
        } else {
            scale_pct(base, self.turret_damage_bonus_pct)
        }
    }

    pub fn scale_collection(self, base: i64) -> i64 {
        if base <= 0 || self.collection_bonus_pct == 0 {
            return base;
        }
        let numerator = (base as i128).saturating_mul(100_i128 + self.collection_bonus_pct as i128);
        let scaled = (numerator + 50) / 100;
        i64::try_from(scaled).unwrap_or(i64::MAX)
    }
}

fn scale_pct(base: u32, bonus_pct: u32) -> u32 {
    if bonus_pct == 0 {
        return base;
    }
    let numerator = (base as u64).saturating_mul(100_u64 + bonus_pct as u64);
    let scaled = (numerator + 50) / 100;
    u32::try_from(scaled).unwrap_or(u32::MAX)
}

pub fn research_catalog() -> Vec<ResearchTechDefinition> {
    vec![
        ResearchTechDefinition {
            id: "armor_1".to_owned(),
            name: "تدريع تكتيكي I".to_owned(),
            description: "يزيد صحة جميع الوحدات القتالية بنسبة 15%".to_owned(),
            min_level: 1,
            requires_dedicated_lab: false,
            prerequisite_ids: Vec::new(),
            duration_seconds: 20,
            cost: ResourceBundle {
                gold: 400,
                wood: 250,
                steel: 300,
                ..Default::default()
            },
            required_inventory: BTreeMap::new(),
            experience_reward: 15,
            unit_hp_bonus_pct: 15,
            unit_damage_bonus_pct: 0,
            unit_range_bonus: 0,
            unit_speed_bonus: 0,
            turret_damage_bonus_pct: 0,
            training_speed_bonus_pct: 0,
            collection_bonus_pct: 0,
        },
        ResearchTechDefinition {
            id: "weapons_1".to_owned(),
            name: "معايرة الأسلحة I".to_owned(),
            description: "يرفع ضرر هجوم جميع الوحدات بنسبة 15%".to_owned(),
            min_level: 1,
            requires_dedicated_lab: false,
            prerequisite_ids: Vec::new(),
            duration_seconds: 25,
            cost: ResourceBundle {
                gold: 500,
                oil: 200,
                steel: 350,
                ..Default::default()
            },
            required_inventory: BTreeMap::new(),
            experience_reward: 15,
            unit_hp_bonus_pct: 0,
            unit_damage_bonus_pct: 15,
            unit_range_bonus: 0,
            unit_speed_bonus: 0,
            turret_damage_bonus_pct: 0,
            training_speed_bonus_pct: 0,
            collection_bonus_pct: 0,
        },
        ResearchTechDefinition {
            id: "defense_1".to_owned(),
            name: "شبكة الدفاع الآلي I".to_owned(),
            description: "يزيد ضرر الأبراج والمخابئ الدفاعية بنسبة 25%".to_owned(),
            min_level: 2,
            requires_dedicated_lab: false,
            prerequisite_ids: Vec::new(),
            duration_seconds: 30,
            cost: ResourceBundle {
                gold: 600,
                wood: 300,
                steel: 500,
                ..Default::default()
            },
            required_inventory: BTreeMap::new(),
            experience_reward: 20,
            unit_hp_bonus_pct: 0,
            unit_damage_bonus_pct: 0,
            unit_range_bonus: 0,
            unit_speed_bonus: 0,
            turret_damage_bonus_pct: 25,
            training_speed_bonus_pct: 0,
            collection_bonus_pct: 0,
        },
        ResearchTechDefinition {
            id: "economy_1".to_owned(),
            name: "تكرير وتعدين الموارد I".to_owned(),
            description: "يرفع عائد تحصيل الذهب والخشب والنفط والفولاذ من المصانع بنسبة 15%".to_owned(),
            min_level: 2,
            requires_dedicated_lab: false,
            prerequisite_ids: Vec::new(),
            duration_seconds: 35,
            cost: ResourceBundle {
                gold: 650,
                wood: 400,
                steel: 350,
                ..Default::default()
            },
            required_inventory: BTreeMap::new(),
            experience_reward: 25,
            unit_hp_bonus_pct: 0,
            unit_damage_bonus_pct: 0,
            unit_range_bonus: 0,
            unit_speed_bonus: 0,
            turret_damage_bonus_pct: 0,
            training_speed_bonus_pct: 0,
            collection_bonus_pct: 15,
        },
        ResearchTechDefinition {
            id: "engines_1".to_owned(),
            name: "محركات الدفع السريع".to_owned(),
            description: "يزيد سرعة حركة الوحدات بمقدار +1 خلية في كل دورة".to_owned(),
            min_level: 3,
            requires_dedicated_lab: false,
            prerequisite_ids: vec!["armor_1".to_owned()],
            duration_seconds: 40,
            cost: ResourceBundle {
                gold: 900,
                oil: 700,
                steel: 400,
                ..Default::default()
            },
            required_inventory: BTreeMap::new(),
            experience_reward: 30,
            unit_hp_bonus_pct: 0,
            unit_damage_bonus_pct: 0,
            unit_range_bonus: 0,
            unit_speed_bonus: 1,
            turret_damage_bonus_pct: 0,
            training_speed_bonus_pct: 0,
            collection_bonus_pct: 0,
        },
        ResearchTechDefinition {
            id: "optics_1".to_owned(),
            name: "أنظمة الاستهداف بعيدة المدى".to_owned(),
            description: "يزيد مدى هجوم الوحدات القتالية بمقدار +1 خلية".to_owned(),
            min_level: 3,
            requires_dedicated_lab: false,
            prerequisite_ids: vec!["weapons_1".to_owned()],
            duration_seconds: 45,
            cost: ResourceBundle {
                gold: 1_000,
                oil: 500,
                steel: 800,
                ..Default::default()
            },
            required_inventory: BTreeMap::new(),
            experience_reward: 35,
            unit_hp_bonus_pct: 0,
            unit_damage_bonus_pct: 0,
            unit_range_bonus: 1,
            unit_speed_bonus: 0,
            turret_damage_bonus_pct: 0,
            training_speed_bonus_pct: 0,
            collection_bonus_pct: 0,
        },
        ResearchTechDefinition {
            id: "logistics_1".to_owned(),
            name: "لوجستيات التدريب السريع I".to_owned(),
            description: "يقلص وقت تدريب الوحدات في الثكنات والمصانع بنسبة 20%".to_owned(),
            min_level: 4,
            requires_dedicated_lab: false,
            prerequisite_ids: vec!["defense_1".to_owned()],
            duration_seconds: 45,
            cost: ResourceBundle {
                gold: 1_200,
                wood: 800,
                steel: 600,
                ..Default::default()
            },
            required_inventory: BTreeMap::new(),
            experience_reward: 35,
            unit_hp_bonus_pct: 0,
            unit_damage_bonus_pct: 0,
            unit_range_bonus: 0,
            unit_speed_bonus: 0,
            turret_damage_bonus_pct: 0,
            training_speed_bonus_pct: 20,
            collection_bonus_pct: 0,
        },
        ResearchTechDefinition {
            id: "armor_2".to_owned(),
            name: "دروع التيتانيوم المركبة II".to_owned(),
            description: "يزيد صحة جميع الوحدات بنسبة 20% إضافية".to_owned(),
            min_level: 5,
            requires_dedicated_lab: false,
            prerequisite_ids: vec!["armor_1".to_owned()],
            duration_seconds: 60,
            cost: ResourceBundle {
                gold: 1_600,
                oil: 900,
                steel: 1_400,
                ..Default::default()
            },
            required_inventory: BTreeMap::new(),
            experience_reward: 50,
            unit_hp_bonus_pct: 20,
            unit_damage_bonus_pct: 0,
            unit_range_bonus: 0,
            unit_speed_bonus: 0,
            turret_damage_bonus_pct: 0,
            training_speed_bonus_pct: 0,
            collection_bonus_pct: 0,
        },
        ResearchTechDefinition {
            id: "defense_2".to_owned(),
            name: "رادارات وأبراج الدفاع الموجهة II".to_owned(),
            description: "يتطلب مختبر أبحاث: يرفع ضرر الأبراج والمخابئ بنسبة 35% إضافية".to_owned(),
            min_level: 5,
            requires_dedicated_lab: true,
            prerequisite_ids: vec!["defense_1".to_owned()],
            duration_seconds: 60,
            cost: ResourceBundle {
                gold: 1_800,
                oil: 1_000,
                steel: 1_300,
                ..Default::default()
            },
            required_inventory: BTreeMap::new(),
            experience_reward: 55,
            unit_hp_bonus_pct: 0,
            unit_damage_bonus_pct: 0,
            unit_range_bonus: 0,
            unit_speed_bonus: 0,
            turret_damage_bonus_pct: 35,
            training_speed_bonus_pct: 0,
            collection_bonus_pct: 0,
        },
        ResearchTechDefinition {
            id: "economy_2".to_owned(),
            name: "مناجم ومصافي آلية II".to_owned(),
            description: "يتطلب مختبر أبحاث: يزيد عائد تحصيل الموارد بنسبة 25% إضافية".to_owned(),
            min_level: 5,
            requires_dedicated_lab: true,
            prerequisite_ids: vec!["economy_1".to_owned()],
            duration_seconds: 65,
            cost: ResourceBundle {
                gold: 1_900,
                wood: 1_100,
                oil: 800,
                steel: 900,
                ..Default::default()
            },
            required_inventory: BTreeMap::new(),
            experience_reward: 55,
            unit_hp_bonus_pct: 0,
            unit_damage_bonus_pct: 0,
            unit_range_bonus: 0,
            unit_speed_bonus: 0,
            turret_damage_bonus_pct: 0,
            training_speed_bonus_pct: 0,
            collection_bonus_pct: 25,
        },
        ResearchTechDefinition {
            id: "weapons_2".to_owned(),
            name: "ذخيرة الطاقة عالية الاختراق II".to_owned(),
            description: "يزيد ضرر هجوم جميع الوحدات بنسبة 25% إضافية".to_owned(),
            min_level: 6,
            requires_dedicated_lab: false,
            prerequisite_ids: vec!["weapons_1".to_owned(), "optics_1".to_owned()],
            duration_seconds: 75,
            cost: ResourceBundle {
                gold: 2_000,
                oil: 1_500,
                steel: 1_600,
                ..Default::default()
            },
            required_inventory: BTreeMap::new(),
            experience_reward: 65,
            unit_hp_bonus_pct: 0,
            unit_damage_bonus_pct: 25,
            unit_range_bonus: 0,
            unit_speed_bonus: 0,
            turret_damage_bonus_pct: 0,
            training_speed_bonus_pct: 0,
            collection_bonus_pct: 0,
        },
        ResearchTechDefinition {
            id: "logistics_2".to_owned(),
            name: "خطوط التجميع العسكري II".to_owned(),
            description: "يتطلب مختبر أبحاث: يقلص زمن طابور التدريب بنسبة 25% إضافية".to_owned(),
            min_level: 6,
            requires_dedicated_lab: true,
            prerequisite_ids: vec!["logistics_1".to_owned()],
            duration_seconds: 70,
            cost: ResourceBundle {
                gold: 2_200,
                wood: 1_400,
                oil: 1_000,
                steel: 1_500,
                ..Default::default()
            },
            required_inventory: BTreeMap::new(),
            experience_reward: 70,
            unit_hp_bonus_pct: 0,
            unit_damage_bonus_pct: 0,
            unit_range_bonus: 0,
            unit_speed_bonus: 0,
            turret_damage_bonus_pct: 0,
            training_speed_bonus_pct: 25,
            collection_bonus_pct: 0,
        },
        ResearchTechDefinition {
            id: "armor_3".to_owned(),
            name: "دروع البلازما المتقدمة III".to_owned(),
            description: "يتطلب مختبر أبحاث: يرفع صحة وحداتك بنسبة 25% إضافية".to_owned(),
            min_level: 7,
            requires_dedicated_lab: true,
            prerequisite_ids: vec!["armor_2".to_owned()],
            duration_seconds: 90,
            cost: ResourceBundle {
                gold: 3_200,
                oil: 2_200,
                steel: 2_600,
                ..Default::default()
            },
            required_inventory: BTreeMap::new(),
            experience_reward: 95,
            unit_hp_bonus_pct: 25,
            unit_damage_bonus_pct: 0,
            unit_range_bonus: 0,
            unit_speed_bonus: 0,
            turret_damage_bonus_pct: 0,
            training_speed_bonus_pct: 0,
            collection_bonus_pct: 0,
        },
        ResearchTechDefinition {
            id: "weapons_3".to_owned(),
            name: "مدافع الأيون والليزر الثقيل III".to_owned(),
            description: "يتطلب مختبر أبحاث: يرفع ضرر وحداتك القتالية بنسبة 30% إضافية".to_owned(),
            min_level: 8,
            requires_dedicated_lab: true,
            prerequisite_ids: vec!["weapons_2".to_owned()],
            duration_seconds: 100,
            cost: ResourceBundle {
                gold: 3_800,
                oil: 2_800,
                steel: 3_000,
                ..Default::default()
            },
            required_inventory: BTreeMap::new(),
            experience_reward: 110,
            unit_hp_bonus_pct: 0,
            unit_damage_bonus_pct: 30,
            unit_range_bonus: 0,
            unit_speed_bonus: 0,
            turret_damage_bonus_pct: 0,
            training_speed_bonus_pct: 0,
            collection_bonus_pct: 0,
        },
    ]
}

pub fn find_research_tech(tech_id: &str) -> Option<ResearchTechDefinition> {
    research_catalog().into_iter().find(|entry| entry.id == tech_id)
}

pub fn compute_research_bonuses(completed_research: &BTreeSet<String>) -> ResearchBonusSummary {
    let mut summary = ResearchBonusSummary::default();
    if completed_research.is_empty() {
        return summary;
    }
    for tech in research_catalog() {
        if completed_research.contains(&tech.id) {
            summary.unit_hp_bonus_pct = summary.unit_hp_bonus_pct.saturating_add(tech.unit_hp_bonus_pct);
            summary.unit_damage_bonus_pct = summary.unit_damage_bonus_pct.saturating_add(tech.unit_damage_bonus_pct);
            summary.unit_range_bonus = summary.unit_range_bonus.saturating_add(tech.unit_range_bonus);
            summary.unit_speed_bonus = summary.unit_speed_bonus.saturating_add(tech.unit_speed_bonus);
            summary.turret_damage_bonus_pct = summary.turret_damage_bonus_pct.saturating_add(tech.turret_damage_bonus_pct);
            summary.training_speed_bonus_pct = summary.training_speed_bonus_pct.saturating_add(tech.training_speed_bonus_pct);
            summary.collection_bonus_pct = summary.collection_bonus_pct.saturating_add(tech.collection_bonus_pct);
        }
    }
    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn research_bonuses_accumulate_from_completed_techs() {
        let mut completed = BTreeSet::new();
        completed.insert("armor_1".to_owned());
        completed.insert("armor_2".to_owned());
        completed.insert("weapons_1".to_owned());
        completed.insert("optics_1".to_owned());
        completed.insert("economy_1".to_owned());
        let summary = compute_research_bonuses(&completed);
        assert_eq!(summary.unit_hp_bonus_pct, 35);
        assert_eq!(summary.unit_damage_bonus_pct, 15);
        assert_eq!(summary.unit_range_bonus, 1);
        assert_eq!(summary.collection_bonus_pct, 15);
        assert_eq!(summary.scale_unit_hp(100), 135);
        assert_eq!(summary.scale_unit_damage(20), 23);
        assert_eq!(summary.scale_collection(100), 115);
    }
}
