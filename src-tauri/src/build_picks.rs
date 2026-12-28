//! What the player chose in champion select instead of the suggested build.
//! Kept apart from it, so a new suggestion (the lane opponent became known)
//! does not undo a choice, and a choice can be taken back.

use crate::models::{BuildAlternatives, ChampionBuild, RuneBuild};

#[derive(Debug, Clone, Default)]
pub struct BuildPicks {
    pub runes: Option<RuneBuild>,
    pub spells: Option<[i64; 2]>,
    starter: Option<Vec<i64>>,
    boots: Option<Vec<i64>>,
    core: Option<Vec<i64>>,
    /// Priority and level by level.
    skills: Option<(Vec<String>, Vec<String>)>,
}

/// What a choice changes in the client. Start, boots, core and skill order are
/// all in the item set (the skill order is its title).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Part { Runes, Spells, ItemSet }

impl BuildPicks {
    /// Chooses option `index` of a category; `None` goes back to the suggested one.
    pub fn pick(&mut self, category: &str, index: Option<usize>, alts: &BuildAlternatives) -> Result<Part, String> {
        fn at<T>(list: &[T], index: Option<usize>) -> Result<Option<&T>, String> {
            index.map(|i| list.get(i).ok_or_else(|| "That option is gone".to_string())).transpose()
        }
        Ok(match category {
            "runes" => { self.runes = at(&alts.runes, index)?.map(|o| o.build.clone()); Part::Runes }
            "spells" => { self.spells = at(&alts.summoner_spells, index)?.map(|o| o.ids); Part::Spells }
            "starter" => { self.starter = at(&alts.starter_items, index)?.map(|o| o.ids.clone()); Part::ItemSet }
            "boots" => { self.boots = at(&alts.boots, index)?.map(|o| o.ids.clone()); Part::ItemSet }
            "core" => { self.core = at(&alts.core_items, index)?.map(|o| o.ids.clone()); Part::ItemSet }
            "skills" => { self.skills = at(&alts.skills, index)?.map(|o| (o.priority.clone(), o.levels.clone())); Part::ItemSet }
            _ => return Err(format!("Unknown category: {category}")),
        })
    }

    /// The suggested build with the player's choices in it.
    pub fn on(&self, suggested: &ChampionBuild) -> ChampionBuild {
        let mut b = suggested.clone();
        if let Some(r) = &self.runes { b.runes = Some(r.clone()); }
        if let Some(s) = self.spells { b.summoner_spells = Some(s); }
        if let Some(i) = &self.starter { b.starter_items = i.clone(); }
        if let Some(i) = &self.boots { b.boots = i.clone(); }
        if let Some(i) = &self.core { b.core_items = i.clone(); }
        if let Some((order, levels)) = &self.skills { b.skill_order = order.clone(); b.skill_levels = levels.clone(); }
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{ItemOption, SkillOption};

    fn item(ids: &[i64]) -> ItemOption { ItemOption { ids: ids.to_vec(), win_rate: 0.5, pick_rate: 0.5, games: 9 } }
    fn alts() -> BuildAlternatives {
        BuildAlternatives {
            runes: vec![], summoner_spells: vec![], starter_items: vec![], item_pool: vec![],
            core_items: vec![item(&[1, 2, 3]), item(&[4, 5, 6])],
            boots: vec![item(&[10]), item(&[11])],
            skills: vec![SkillOption { priority: vec!["E".into()], levels: vec!["E".into(), "Q".into()], win_rate: 0.5, pick_rate: 0.5, games: 9 }],
        }
    }
    fn build(core: &[i64], boots: &[i64]) -> ChampionBuild {
        ChampionBuild { runes: None, summoner_spells: None, starter_items: vec![7], core_items: core.to_vec(), boots: boots.to_vec(), skill_order: vec!["Q".into()], skill_levels: vec![] }
    }

    #[test]
    fn a_choice_survives_a_new_suggestion() {
        let mut p = BuildPicks::default();
        assert_eq!(p.pick("core", Some(1), &alts()), Ok(Part::ItemSet));
        // The matchup changes both core and boots; only the boots follow.
        let b = p.on(&build(&[1, 2, 9], &[11]));
        assert_eq!((b.core_items, b.boots, b.starter_items), (vec![4, 5, 6], vec![11], vec![7]));
    }

    #[test]
    fn a_choice_can_be_taken_back() {
        let mut p = BuildPicks::default();
        p.pick("core", Some(1), &alts()).unwrap();
        p.pick("skills", Some(0), &alts()).unwrap();
        p.pick("core", None, &alts()).unwrap();
        let b = p.on(&build(&[1, 2, 9], &[10]));
        assert_eq!((b.core_items, b.skill_order, b.skill_levels.len()), (vec![1, 2, 9], vec!["E".to_string()], 2));
    }

    #[test]
    fn an_unknown_option_changes_nothing() {
        let mut p = BuildPicks::default();
        p.pick("boots", Some(1), &alts()).unwrap();
        assert!(p.pick("boots", Some(5), &alts()).is_err());
        assert!(p.pick("hats", Some(0), &alts()).is_err());
        assert_eq!(p.on(&build(&[], &[10])).boots, vec![11]);
    }
}
