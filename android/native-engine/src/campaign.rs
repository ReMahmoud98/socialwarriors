//! Offline Campaign & Mission stage definitions, enemy base layouts, and battle outcomes.
//!
//! Battles run on temporary scenario maps while safely backing up the player's home empire
//! inside `World::active_campaign` so retreating, winning, or restoring a save never loses
//! home structures, resources, or worker state.

use crate::{BuildingInstance, GridPoint, ResourceBundle, TrainingQueueItem, UnitInstance, World, WorkerProductionJob};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignPlacedBuilding {
    pub definition_id: i64,
    pub position: GridPoint,
    pub rotation_quadrants: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignSpawnUnit {
    pub definition_id: i64,
    pub position: GridPoint,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CampaignStageDefinition {
    pub id: u32,
    pub title: String,
    pub description: String,
    pub min_level: u16,
    pub prerequisite_stage_id: Option<u32>,
    pub map_width: u16,
    pub map_height: u16,
    pub enemy_buildings: Vec<CampaignPlacedBuilding>,
    pub enemy_units: Vec<CampaignSpawnUnit>,
    pub deploy_zone: Vec<GridPoint>,
    pub reward_resources: ResourceBundle,
    pub reward_experience: u64,
    pub reward_inventory: BTreeMap<i64, u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CampaignBattleOutcome {
    Ongoing,
    Victory,
    Defeat,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveCampaignState {
    pub stage_id: u32,
    pub started_at: u64,
    pub outcome: CampaignBattleOutcome,
    pub reward_claimed: bool,
    pub home_width: u16,
    pub home_height: u16,
    pub home_buildings: BTreeMap<u64, BuildingInstance>,
    pub home_units: BTreeMap<u64, UnitInstance>,
    pub home_worker_jobs: BTreeMap<u64, WorkerProductionJob>,
    pub home_training_queue: Vec<TrainingQueueItem>,
    pub home_next_instance_id: u64,
    pub home_tick: u64,
}

pub fn campaign_catalog() -> Vec<CampaignStageDefinition> {
    let deploy_row = |width: i32, height: i32| -> Vec<GridPoint> {
        let mut cells = Vec::new();
        let max_y = (height - 1).clamp(4, 18);
        for y in 1..=max_y {
            for x in 0..4 {
                if x < width {
                    cells.push(GridPoint { x, y });
                }
            }
        }
        cells
    };

    vec![
        CampaignStageDefinition {
            id: 1,
            title: "المهمة 1: نقطة المراقبة الحدودية".to_owned(),
            description: "دمّر موقع الاستطلاع المعادي لتحرير الإمدادات الأولية".to_owned(),
            min_level: 1,
            prerequisite_stage_id: None,
            map_width: 18,
            map_height: 18,
            enemy_buildings: vec![
                CampaignPlacedBuilding { definition_id: 22, position: GridPoint { x: 11, y: 6 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 2, position: GridPoint { x: 13, y: 9 }, rotation_quadrants: 0 },
            ],
            enemy_units: vec![
                CampaignSpawnUnit { definition_id: 1007, position: GridPoint { x: 9, y: 7 } },
                CampaignSpawnUnit { definition_id: 1007, position: GridPoint { x: 9, y: 9 } },
            ],
            deploy_zone: deploy_row(18, 18),
            reward_resources: ResourceBundle { gold: 1_200, wood: 800, oil: 400, steel: 600, cash: 5 },
            reward_experience: 45,
            reward_inventory: [(2, 1)].into_iter().collect(),
        },
        CampaignStageDefinition {
            id: 2,
            title: "المهمة 2: مخازن الوقود الشرقية".to_owned(),
            description: "اختراق خط المخابئ والاستيلاء على مصفاة النفط".to_owned(),
            min_level: 1,
            prerequisite_stage_id: Some(1),
            map_width: 18,
            map_height: 18,
            enemy_buildings: vec![
                CampaignPlacedBuilding { definition_id: 50, position: GridPoint { x: 10, y: 5 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 22, position: GridPoint { x: 10, y: 10 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 3, position: GridPoint { x: 14, y: 7 }, rotation_quadrants: 0 },
            ],
            enemy_units: vec![
                CampaignSpawnUnit { definition_id: 1007, position: GridPoint { x: 8, y: 6 } },
                CampaignSpawnUnit { definition_id: 1008, position: GridPoint { x: 8, y: 9 } },
                CampaignSpawnUnit { definition_id: 1006, position: GridPoint { x: 12, y: 7 } },
            ],
            deploy_zone: deploy_row(18, 18),
            reward_resources: ResourceBundle { gold: 2_000, wood: 1_000, oil: 1_200, steel: 900, cash: 8 },
            reward_experience: 80,
            reward_inventory: [(17, 1)].into_iter().collect(),
        },
        CampaignStageDefinition {
            id: 3,
            title: "المهمة 3: ثكنة المدرعات الحمراء".to_owned(),
            description: "مواجهة الدبابات الحمراء وحطّم مركز قيادتها الميداني".to_owned(),
            min_level: 2,
            prerequisite_stage_id: Some(2),
            map_width: 20,
            map_height: 20,
            enemy_buildings: vec![
                CampaignPlacedBuilding { definition_id: 22, position: GridPoint { x: 10, y: 4 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 22, position: GridPoint { x: 10, y: 12 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 26, position: GridPoint { x: 14, y: 7 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 4, position: GridPoint { x: 15, y: 12 }, rotation_quadrants: 0 },
            ],
            enemy_units: vec![
                CampaignSpawnUnit { definition_id: 1002, position: GridPoint { x: 9, y: 8 } },
                CampaignSpawnUnit { definition_id: 1008, position: GridPoint { x: 8, y: 5 } },
                CampaignSpawnUnit { definition_id: 1008, position: GridPoint { x: 8, y: 11 } },
            ],
            deploy_zone: deploy_row(20, 20),
            reward_resources: ResourceBundle { gold: 3_200, wood: 1_500, oil: 1_500, steel: 2_000, cash: 10 },
            reward_experience: 120,
            reward_inventory: [(1, 1), (14, 1)].into_iter().collect(),
        },
        CampaignStageDefinition {
            id: 4,
            title: "المهمة 4: بطارية الصواريخ المحصنة".to_owned(),
            description: "تجاوز راجمات الصواريخ والمخابئ المدرعة".to_owned(),
            min_level: 3,
            prerequisite_stage_id: Some(3),
            map_width: 20,
            map_height: 20,
            enemy_buildings: vec![
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 12, y: 5 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 50, position: GridPoint { x: 11, y: 10 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 22, position: GridPoint { x: 15, y: 8 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 30, position: GridPoint { x: 14, y: 13 }, rotation_quadrants: 0 },
            ],
            enemy_units: vec![
                CampaignSpawnUnit { definition_id: 1002, position: GridPoint { x: 9, y: 6 } },
                CampaignSpawnUnit { definition_id: 1010, position: GridPoint { x: 9, y: 10 } },
                CampaignSpawnUnit { definition_id: 1015, position: GridPoint { x: 13, y: 9 } },
            ],
            deploy_zone: deploy_row(20, 20),
            reward_resources: ResourceBundle { gold: 4_500, wood: 2_200, oil: 2_500, steel: 2_800, cash: 15 },
            reward_experience: 180,
            reward_inventory: [(16, 1), (21, 1)].into_iter().collect(),
        },
        CampaignStageDefinition {
            id: 5,
            title: "المهمة 5: القاعدة الجوية المنيعة".to_owned(),
            description: "اسحق الأسراب الجوية والمدفعية الثقيلة للعدو".to_owned(),
            min_level: 4,
            prerequisite_stage_id: Some(4),
            map_width: 20,
            map_height: 20,
            enemy_buildings: vec![
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 11, y: 4 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 11, y: 12 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 54, position: GridPoint { x: 14, y: 6 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 26, position: GridPoint { x: 15, y: 11 }, rotation_quadrants: 0 },
            ],
            enemy_units: vec![
                CampaignSpawnUnit { definition_id: 1015, position: GridPoint { x: 10, y: 7 } },
                CampaignSpawnUnit { definition_id: 1027, position: GridPoint { x: 10, y: 10 } },
                CampaignSpawnUnit { definition_id: 1002, position: GridPoint { x: 9, y: 5 } },
                CampaignSpawnUnit { definition_id: 1010, position: GridPoint { x: 9, y: 12 } },
            ],
            deploy_zone: deploy_row(20, 20),
            reward_resources: ResourceBundle { gold: 6_500, wood: 3_000, oil: 4_000, steel: 4_000, cash: 25 },
            reward_experience: 260,
            reward_inventory: [(37, 1), (38, 1)].into_iter().collect(),
        },
        CampaignStageDefinition {
            id: 6,
            title: "المهمة 6: قلعة النواة والميكات".to_owned(),
            description: "المعركة ضد حصن الميكات وراجمات الدفاع الثقيلة".to_owned(),
            min_level: 5,
            prerequisite_stage_id: Some(5),
            map_width: 22,
            map_height: 22,
            enemy_buildings: vec![
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 12, y: 4 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 12, y: 14 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 50, position: GridPoint { x: 11, y: 9 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 89, position: GridPoint { x: 16, y: 4 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 26, position: GridPoint { x: 16, y: 9 }, rotation_quadrants: 0 },
            ],
            enemy_units: vec![
                CampaignSpawnUnit { definition_id: 1287, position: GridPoint { x: 10, y: 8 } },
                CampaignSpawnUnit { definition_id: 1245, position: GridPoint { x: 10, y: 11 } },
                CampaignSpawnUnit { definition_id: 1027, position: GridPoint { x: 13, y: 6 } },
                CampaignSpawnUnit { definition_id: 1015, position: GridPoint { x: 13, y: 12 } },
                CampaignSpawnUnit { definition_id: 1002, position: GridPoint { x: 9, y: 6 } },
            ],
            deploy_zone: deploy_row(22, 22),
            reward_resources: ResourceBundle { gold: 10_000, wood: 5_000, oil: 6_000, steel: 6_500, cash: 50 },
            reward_experience: 400,
            reward_inventory: [(1, 2), (2, 2), (17, 2)].into_iter().collect(),
        },
        CampaignStageDefinition {
            id: 7,
            title: "المهمة 7: ممر الصواعق الجبلي".to_owned(),
            description: "اقتحام الممر الضيق المحروس بأبراج الصواريخ والدبابات الثقيلة".to_owned(),
            min_level: 6,
            prerequisite_stage_id: Some(6),
            map_width: 22,
            map_height: 22,
            enemy_buildings: vec![
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 10, y: 3 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 50, position: GridPoint { x: 10, y: 9 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 10, y: 15 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 22, position: GridPoint { x: 15, y: 6 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 26, position: GridPoint { x: 16, y: 11 }, rotation_quadrants: 0 },
            ],
            enemy_units: vec![
                CampaignSpawnUnit { definition_id: 1027, position: GridPoint { x: 9, y: 6 } },
                CampaignSpawnUnit { definition_id: 1027, position: GridPoint { x: 9, y: 12 } },
                CampaignSpawnUnit { definition_id: 1010, position: GridPoint { x: 12, y: 8 } },
                CampaignSpawnUnit { definition_id: 1015, position: GridPoint { x: 13, y: 14 } },
                CampaignSpawnUnit { definition_id: 1287, position: GridPoint { x: 14, y: 9 } },
            ],
            deploy_zone: deploy_row(22, 22),
            reward_resources: ResourceBundle { gold: 13_000, wood: 6_500, oil: 7_500, steel: 8_000, cash: 60 },
            reward_experience: 520,
            reward_inventory: [(14, 2), (16, 2)].into_iter().collect(),
        },
        CampaignStageDefinition {
            id: 8,
            title: "المهمة 8: ترسانة الحديد المصهور".to_owned(),
            description: "تدمير مجمّع مصانع الفولاذ وخطوط إمداد المدرعات".to_owned(),
            min_level: 7,
            prerequisite_stage_id: Some(7),
            map_width: 22,
            map_height: 22,
            enemy_buildings: vec![
                CampaignPlacedBuilding { definition_id: 50, position: GridPoint { x: 10, y: 5 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 50, position: GridPoint { x: 10, y: 14 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 14, y: 9 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 4, position: GridPoint { x: 17, y: 4 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 4, position: GridPoint { x: 17, y: 14 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 30, position: GridPoint { x: 16, y: 9 }, rotation_quadrants: 0 },
            ],
            enemy_units: vec![
                CampaignSpawnUnit { definition_id: 1245, position: GridPoint { x: 9, y: 8 } },
                CampaignSpawnUnit { definition_id: 1245, position: GridPoint { x: 9, y: 12 } },
                CampaignSpawnUnit { definition_id: 1027, position: GridPoint { x: 12, y: 6 } },
                CampaignSpawnUnit { definition_id: 1027, position: GridPoint { x: 12, y: 15 } },
                CampaignSpawnUnit { definition_id: 1015, position: GridPoint { x: 15, y: 7 } },
            ],
            deploy_zone: deploy_row(22, 22),
            reward_resources: ResourceBundle { gold: 16_000, wood: 8_000, oil: 9_000, steel: 10_000, cash: 75 },
            reward_experience: 680,
            reward_inventory: [(21, 2), (37, 2)].into_iter().collect(),
        },
        CampaignStageDefinition {
            id: 9,
            title: "المهمة 9: أسطول السماء المشتعل".to_owned(),
            description: "السيطرة على مدرجات الإقلاع وإسقاط أسراب المروحيات والطائرات".to_owned(),
            min_level: 8,
            prerequisite_stage_id: Some(8),
            map_width: 24,
            map_height: 24,
            enemy_buildings: vec![
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 11, y: 4 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 11, y: 11 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 11, y: 18 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 54, position: GridPoint { x: 16, y: 5 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 54, position: GridPoint { x: 16, y: 15 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 26, position: GridPoint { x: 19, y: 10 }, rotation_quadrants: 0 },
            ],
            enemy_units: vec![
                CampaignSpawnUnit { definition_id: 1015, position: GridPoint { x: 10, y: 7 } },
                CampaignSpawnUnit { definition_id: 1015, position: GridPoint { x: 10, y: 14 } },
                CampaignSpawnUnit { definition_id: 1015, position: GridPoint { x: 14, y: 10 } },
                CampaignSpawnUnit { definition_id: 1287, position: GridPoint { x: 13, y: 6 } },
                CampaignSpawnUnit { definition_id: 1287, position: GridPoint { x: 13, y: 16 } },
                CampaignSpawnUnit { definition_id: 1027, position: GridPoint { x: 9, y: 10 } },
            ],
            deploy_zone: deploy_row(24, 24),
            reward_resources: ResourceBundle { gold: 20_000, wood: 9_500, oil: 12_000, steel: 11_000, cash: 90 },
            reward_experience: 850,
            reward_inventory: [(38, 2), (17, 3)].into_iter().collect(),
        },
        CampaignStageDefinition {
            id: 10,
            title: "المهمة 10: مفاعل الطاقة النووية".to_owned(),
            description: "تجاوز المخابئ المحصنة وفكّك شبكة المفاعلات التي تغذي العدو".to_owned(),
            min_level: 9,
            prerequisite_stage_id: Some(9),
            map_width: 24,
            map_height: 24,
            enemy_buildings: vec![
                CampaignPlacedBuilding { definition_id: 50, position: GridPoint { x: 10, y: 5 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 11, y: 11 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 50, position: GridPoint { x: 10, y: 17 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 89, position: GridPoint { x: 17, y: 5 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 89, position: GridPoint { x: 17, y: 15 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 26, position: GridPoint { x: 19, y: 10 }, rotation_quadrants: 0 },
            ],
            enemy_units: vec![
                CampaignSpawnUnit { definition_id: 1307, position: GridPoint { x: 12, y: 10 } },
                CampaignSpawnUnit { definition_id: 1287, position: GridPoint { x: 10, y: 8 } },
                CampaignSpawnUnit { definition_id: 1245, position: GridPoint { x: 10, y: 14 } },
                CampaignSpawnUnit { definition_id: 1015, position: GridPoint { x: 15, y: 8 } },
                CampaignSpawnUnit { definition_id: 1027, position: GridPoint { x: 15, y: 14 } },
            ],
            deploy_zone: deploy_row(24, 24),
            reward_resources: ResourceBundle { gold: 25_000, wood: 12_000, oil: 14_000, steel: 15_000, cash: 110 },
            reward_experience: 1_050,
            reward_inventory: [(1, 3), (14, 3)].into_iter().collect(),
        },
        CampaignStageDefinition {
            id: 11,
            title: "المهمة 11: بوابة الانصهار الذري".to_owned(),
            description: "مواجهة طلائع الميكات العملاقة وحرس القصر العسكري".to_owned(),
            min_level: 10,
            prerequisite_stage_id: Some(10),
            map_width: 24,
            map_height: 24,
            enemy_buildings: vec![
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 11, y: 4 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 11, y: 10 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 11, y: 17 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 50, position: GridPoint { x: 15, y: 7 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 50, position: GridPoint { x: 15, y: 14 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 302, position: GridPoint { x: 18, y: 10 }, rotation_quadrants: 0 },
            ],
            enemy_units: vec![
                CampaignSpawnUnit { definition_id: 1307, position: GridPoint { x: 12, y: 7 } },
                CampaignSpawnUnit { definition_id: 1307, position: GridPoint { x: 12, y: 14 } },
                CampaignSpawnUnit { definition_id: 1287, position: GridPoint { x: 10, y: 10 } },
                CampaignSpawnUnit { definition_id: 1245, position: GridPoint { x: 14, y: 11 } },
                CampaignSpawnUnit { definition_id: 1015, position: GridPoint { x: 16, y: 5 } },
                CampaignSpawnUnit { definition_id: 1015, position: GridPoint { x: 16, y: 17 } },
            ],
            deploy_zone: deploy_row(24, 24),
            reward_resources: ResourceBundle { gold: 32_000, wood: 15_000, oil: 18_000, steel: 18_000, cash: 140 },
            reward_experience: 1_300,
            reward_inventory: [(16, 3), (21, 3), (37, 3)].into_iter().collect(),
        },
        CampaignStageDefinition {
            id: 12,
            title: "المهمة 12: المعركة الحاسمة للإمبراطورية".to_owned(),
            description: "الهجوم الأخير على القيادة العليا للعدو لتحقيق النصر الكامل".to_owned(),
            min_level: 11,
            prerequisite_stage_id: Some(11),
            map_width: 24,
            map_height: 24,
            enemy_buildings: vec![
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 10, y: 4 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 10, y: 10 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 128, position: GridPoint { x: 10, y: 18 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 50, position: GridPoint { x: 14, y: 6 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 50, position: GridPoint { x: 14, y: 15 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 54, position: GridPoint { x: 17, y: 4 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 302, position: GridPoint { x: 18, y: 10 }, rotation_quadrants: 0 },
                CampaignPlacedBuilding { definition_id: 26, position: GridPoint { x: 18, y: 17 }, rotation_quadrants: 0 },
            ],
            enemy_units: vec![
                CampaignSpawnUnit { definition_id: 1307, position: GridPoint { x: 12, y: 7 } },
                CampaignSpawnUnit { definition_id: 1307, position: GridPoint { x: 12, y: 13 } },
                CampaignSpawnUnit { definition_id: 1287, position: GridPoint { x: 11, y: 10 } },
                CampaignSpawnUnit { definition_id: 1245, position: GridPoint { x: 13, y: 16 } },
                CampaignSpawnUnit { definition_id: 1015, position: GridPoint { x: 16, y: 9 } },
                CampaignSpawnUnit { definition_id: 1015, position: GridPoint { x: 16, y: 13 } },
                CampaignSpawnUnit { definition_id: 1027, position: GridPoint { x: 9, y: 8 } },
            ],
            deploy_zone: deploy_row(24, 24),
            reward_resources: ResourceBundle { gold: 45_000, wood: 22_000, oil: 25_000, steel: 25_000, cash: 250 },
            reward_experience: 2_000,
            reward_inventory: [(1, 4), (2, 4), (17, 4), (38, 4)].into_iter().collect(),
        },
    ]
}

pub fn find_campaign_stage(stage_id: u32) -> Option<CampaignStageDefinition> {
    campaign_catalog().into_iter().find(|stage| stage.id == stage_id)
}

pub fn is_stage_unlocked(
    stage: &CampaignStageDefinition,
    player_level: u16,
    completed_stages: &BTreeSet<u32>,
) -> bool {
    if player_level < stage.min_level {
        return false;
    }
    stage
        .prerequisite_stage_id
        .is_none_or(|prereq| completed_stages.contains(&prereq))
}
