// Data Dragon's item description HTML as the parts the shop shows: the stats,
// then each passive or active under its name. Lines are separated by <br> only,
// so removing the tags glued everything into one string.

/** Around each number in a text, so the tooltip can bring it out. */
export const NUMBER = /\u0001([^\u0002]*)\u0002/;

export interface ItemEffect {
  /** Empty for text that belongs to no passive or active. */
  name: string;
  active: boolean;
  /** Numbers stand between the marks of `NUMBER`. */
  text: string;
}

export interface ItemText {
  /** "90", "Ability Power" */
  stats: { value: string; label: string }[];
  effects: ItemEffect[];
}

/** The text without its tags; a line break becomes a space. */
export function stripHtml(html: string): string {
  return html
    .replace(/<\/?(?:br|li|p|ul)\b[^>]*>/gi, " ").replace(/<[^>]*>/g, "")
    .replace(/&nbsp;/g, " ").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&amp;/g, "&")
    .replace(/\s+/g, " ").trim();
}

/** The name(s) a line opens with: `<passive>Squall</passive>`. */
const HEADING = /^\s*((?:<(passive|active)>[\s\S]*?<\/\2>\s*)+)/i;

/**
 * CommunityDragon's text for an item, made ready for the parser; null when a
 * value is left that only a running game knows ("@f1@"). One in brackets of
 * its own is a running total and can go.
 */
function withNumbers(markup: string): string | null {
  const html = markup
    .replace(/\s*\((?:<[^>]*>)*@[^@<>]+@(?:<[^>]*>)*\)/g, "")
    .replace(/<number\b[^>]*>([\s\S]*?)<\/number>/gi, "\u0001$1\u0002");
  return /@[^@\s<>]+@|\{\{/.test(html) ? null : html;
}

const plain = (s: string) => s.replace(/[\u0001\u0002]/g, "");

/** What stands after a name: "(40s)", "(8s, max 4 charges)", "(30s) per target". */
const AFTER_NAME = /^\(([^()]*)\)(?:\s+(per [a-z]+))?$/i;

/** `markup` is CommunityDragon's text for the item: Riot's own with the numbers. */
export function parseItemText(description: string, markup?: string): ItemText {
  const html = (description || "").replace(/<flavorText>[\s\S]*?<\/flavorText>/gi, "");
  const block = /<stats>([\s\S]*?)<\/stats>/i.exec(html);

  const stats: ItemText["stats"] = [];
  for (const line of (block?.[1] ?? "").split(/<br\s*\/?>/i)) {
    const text = stripHtml(line);
    const m = /^([+\-]?[\d.,]+\s*%?)\s+(.+)$/.exec(text);
    if (m) stats.push({ value: m[1].replace(/\s/g, ""), label: m[2] });
    else if (text) stats.push({ value: "", label: text });
  }

  const effects: ItemEffect[] = [];
  let open = false; // the last line was part of the same paragraph
  const texts = (markup && withNumbers(markup)) || html.replace(block?.[0] ?? "", "<br><br>");
  for (const raw of texts.split(/<br\s*\/?>|(?=<li\b)/i)) {
    const bullet = /^\s*<li\b/i.test(raw);
    const line = raw.replace(/^\s*<li\b[^>]*>/i, "");
    const m = HEADING.exec(line);
    // The number already says of what: "3% max health Health".
    const text = stripHtml(line).replace(/\b(health|mana)(\u0002?) \1\b/gi, "$1$2");
    if (!text) { open = false; continue; }
    if (m) {
      const name = plain(stripHtml(m[1]));
      const rest = stripHtml(line.slice(m[0].length));
      const after = AFTER_NAME.exec(plain(rest));
      // A sentence may open with the name of a passive: then it is only text.
      if (!rest || after || bullet || /:$/.test(name) || /^:/.test(rest)) {
        const isActive = m[2].toLowerCase() === "active";
        const title = name.replace(/^active\s*[-–:]?\s*/i, "").replace(/\s*:$/, "");
        effects.push({
          // "(0s)" is a cooldown Data Dragon does not know.
          name: (title || "Active") + (after && !/^(0\s*s?|s)?$/.test(after[1].trim()) ? ` (${after.slice(1).filter(Boolean).join(" ")})` : ""),
          active: isActive, text: after ? "" : rest.replace(/^:\s*/, ""),
        });
        open = true;
        continue;
      }
    }
    const last = effects[effects.length - 1];
    if (last && (open || !last.text)) last.text = last.text ? `${last.text} ${text}` : text;
    else effects.push({ name: "", active: false, text });
    open = true;
  }
  return { stats, effects: effects.filter(e => e.name || e.text) };
}
