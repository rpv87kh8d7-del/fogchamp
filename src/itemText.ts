// Data Dragon's item description HTML as the parts the shop shows: the stats,
// then each passive or active under its name. Lines are separated by <br> only,
// so removing the tags glued everything into one string.

export interface ItemEffect {
  /** Empty for text that belongs to no passive or active. */
  name: string;
  active: boolean;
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

export function parseItemText(description: string): ItemText {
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
  for (const raw of html.replace(block?.[0] ?? "", "<br><br>").split(/<br\s*\/?>|(?=<li\b)/i)) {
    const bullet = /^\s*<li\b/i.test(raw);
    const line = raw.replace(/^\s*<li\b[^>]*>/i, "");
    const m = HEADING.exec(line);
    const text = stripHtml(line);
    if (!text) { open = false; continue; }
    if (m) {
      const name = stripHtml(m[1]);
      const rest = stripHtml(line.slice(m[0].length));
      // "(0s)" is a cooldown Data Dragon does not know.
      const cooldown = /^\(([\d.]+)\s*s\)$/.exec(rest);
      // A sentence may open with the name of a passive: then it is only text.
      if (!rest || cooldown || bullet || /:$/.test(name) || /^:/.test(rest)) {
        const isActive = m[2].toLowerCase() === "active";
        const title = name.replace(/^active\s*[-–:]?\s*/i, "").replace(/\s*:$/, "");
        effects.push({
          name: (title || "Active") + (cooldown && Number(cooldown[1]) > 0 ? ` (${cooldown[1]}s)` : ""),
          active: isActive, text: cooldown ? "" : rest.replace(/^:\s*/, ""),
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
