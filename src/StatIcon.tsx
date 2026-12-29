// The game's own icon per item stat, from Community Dragon like the rank and
// role icons.
import { useState } from "react";

const BASE = "https://raw.communitydragon.org/latest/plugins/rcp-be-lol-game-data/global/default/assets/ux/fonts/texticons/lol/";

const ICONS: Record<string, string> = {
  "ability power": "statsicon/scaleap",
  "attack damage": "statsicon/scalead",
  "adaptive force": "statsicon/scaleadaptiveforce",
  "attack speed": "statsicon/scaleas",
  "critical strike chance": "statsicon/scalecrit",
  "critical strike damage": "statsicon/scalecritmult",
  "lethality": "statsicon/scaleapen",
  "armor penetration": "statsicon/scaleapen",
  "magic penetration": "statsicon/scalempen",
  "life steal": "statsicon/scalels",
  "omnivamp": "statsicon/scalesv",
  "health": "statsicon/scalehealth",
  "health regen": "statsicon/scalehpregen",
  "mana": "statsicon/scalemana",
  "mana regen": "statsicon/scalemanaregen",
  "heal and shield power": "statsicon/scalehealshield",
  "armor": "statsicon/scalearmor",
  "magic resist": "statsicon/scalemr",
  "tenacity": "statsicon/scaletenacity",
  "ability haste": "statsicon/scaleah",
  "move speed": "statsicon/scalems",
  "attack range": "statsicon/scalerange",
  "gold": "gameplay/goldcoins",
};

/** The longest names first: "Mana Regen" before "Mana". */
const NAMES = Object.keys(ICONS).sort((a, b) => b.length - a.length);

/** `label` as Riot writes it, e.g. "Base Mana Regen" or "Omnivamp vs. Monsters".
 *  Without an icon the space stays, so the numbers still line up. */
export function StatIcon({ label }: { label: string }) {
  const text = label.toLowerCase();
  const name = NAMES.find(n => text.includes(n));
  const [failed, setFailed] = useState(false);
  if (!name || failed) return <span className="stat-icon" />;
  return <img className="stat-icon" src={`${BASE}${ICONS[name]}.png`} alt="" onError={() => setFailed(true)} />;
}
