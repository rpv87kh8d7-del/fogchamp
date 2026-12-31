// The names of queues and modes. Riot's own code names never reach the screen:
// "KIWI" is ARAM: Mayhem. src-tauri/src/modes.rs decides which have lanes.

const QUEUES: Record<number, string> = {
  400: "Normal Draft", 420: "Ranked Solo", 430: "Normal Blind", 440: "Ranked Flex", 480: "Swiftplay", 490: "Quickplay",
  450: "ARAM", 720: "ARAM Clash", 2400: "ARAM: Mayhem",
  700: "Clash", 870: "Co-op vs. AI", 880: "Co-op vs. AI", 890: "Co-op vs. AI",
  900: "ARURF", 1010: "ARURF", 1900: "URF", 920: "Poro King", 1020: "One for All", 1300: "Nexus Blitz", 1400: "Ultimate Spellbook",
  1700: "Arena", 1710: "Arena", 1810: "Swarm", 1820: "Swarm", 1830: "Swarm", 1840: "Swarm", 2300: "Brawl",
};

/** For custom games and queues newer than the list. */
const MODES: Record<string, string> = {
  CLASSIC: "Normal", SWIFTPLAY: "Swiftplay", PRACTICETOOL: "Practice Tool", ARAM: "ARAM", KIWI: "ARAM: Mayhem", KIWI_JADE: "ARAM: Mayhem",
  JADE: "League Classic", URF: "URF", ARURF: "ARURF", KINGPORO: "Poro King", ONEFORALL: "One for All", NEXUSBLITZ: "Nexus Blitz",
  ULTBOOK: "Ultimate Spellbook", CHERRY: "Arena", STRAWBERRY: "Swarm",
};

export function queueLabel(queueId: number, gameMode: string): string {
  const mode = gameMode.toUpperCase();
  if (mode === "PRACTICETOOL") return MODES[mode];
  return QUEUES[queueId] ?? MODES[mode] ?? "Special mode";
}

/** The groups of the filter over the match history. */
export type ModeGroup = "ranked" | "normal" | "aram";
export function modeGroup(m: { queue_id: number; game_mode: string }): ModeGroup | null {
  if (m.queue_id === 420 || m.queue_id === 440) return "ranked";
  if ([400, 430, 480, 490].includes(m.queue_id)) return "normal";
  const mode = m.game_mode.toUpperCase();
  return m.queue_id === 450 || m.queue_id === 720 || m.queue_id === 2400 || mode === "ARAM" || mode.startsWith("KIWI") ? "aram" : null;
}
