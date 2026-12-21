//! Markdown as the events src/ui/shell/talk.rs reads, which has them from
//! pulldown-cmark.
import { type Token, type Tokens, marked } from "marked";

export type Alignment = "None" | "Left" | "Center" | "Right";
export type Tag =
  | "Paragraph"
  | "BlockQuote"
  | "Item"
  | "TableHead"
  | "TableRow"
  | "TableCell"
  | "Emphasis"
  | "Strong"
  | "Strikethrough"
  | { Heading: number }
  /** The language, or null where it is only indented. */
  | { CodeBlock: string | null }
  /** Its first number, or null where it has bullets. */
  | { List: number | null }
  | { Table: Alignment[] }
  | { Link: string }
  | { Image: string };
export type Event =
  | { Start: Tag }
  | { End: Tag }
  | { Text: string }
  | { Code: string }
  | { InlineHtml: string }
  | { TaskListMarker: boolean }
  | "SoftBreak"
  | "HardBreak"
  | "Rule";

export function parse(text: string): Event[] {
  const out: Event[] = [];
  const within = (tag: Tag, inside: () => void) => {
    out.push({ Start: tag });
    inside();
    out.push({ End: tag });
  };
  const all = (tokens?: Token[]) => tokens?.forEach(one);
  const plain = (text: string) =>
    text.split("\n").forEach((line, i) => {
      if (i > 0) out.push("SoftBreak");
      if (line) out.push({ Text: decode(line) });
    });
  function one(token: Token): void {
    switch (token.type) {
      case "paragraph":
        return within("Paragraph", () => all(token.tokens));
      case "heading":
        return within({ Heading: token.depth }, () => all(token.tokens));
      case "blockquote": {
        // What kind of note it is goes unsaid.
        const kind = /^\[!(note|tip|important|warning|caution)\][ \t]*(\n|$)/i;
        const inside = kind.test(token.text)
          ? marked.lexer(token.text.replace(kind, ""))
          : token.tokens;
        return within("BlockQuote", () => all(inside));
      }
      case "code": {
        const language = token.codeBlockStyle === "indented" ? null : (token.lang ?? "");
        return within({ CodeBlock: language }, () => out.push({ Text: `${token.text}\n` }));
      }
      case "hr":
        out.push("Rule");
        return;
      case "list": {
        const list = token as Tokens.List;
        const first = list.ordered ? Number(list.start) : null;
        return within({ List: first }, () => list.items.forEach((v) => item(v, list.loose)));
      }
      case "table": {
        const table = token as Tokens.Table;
        const aligns = table.align.map(
          (v): Alignment =>
            v ? (`${v[0]!.toUpperCase()}${v.slice(1)}` as Alignment) : "None",
        );
        const cells = (row: Tokens.TableCell[]) =>
          row.forEach((cell) => within("TableCell", () => all(cell.tokens)));
        return within({ Table: aligns }, () => {
          within("TableHead", () => cells(table.header));
          for (const row of table.rows) within("TableRow", () => cells(row));
        });
      }
      case "strong":
        return within("Strong", () => all(token.tokens));
      case "em":
        return within("Emphasis", () => all(token.tokens));
      case "del":
        return within("Strikethrough", () => all(token.tokens));
      case "codespan":
        out.push({ Code: token.text });
        return;
      case "br":
        out.push("HardBreak");
        return;
      case "link":
        // An address by itself is only text.
        if (token.raw === token.text) return plain(token.raw);
        return within({ Link: token.href }, () => all(token.tokens));
      case "image":
        return within({ Image: token.href }, () => plain(token.text));
      case "html":
        if (!token.block) out.push({ InlineHtml: token.raw });
        return;
      case "escape":
        out.push({ Text: token.text });
        return;
      case "text":
        return token.tokens ? all(token.tokens) : plain(token.text);
    }
  }
  function item(v: Tokens.ListItem, loose: boolean): void {
    const mark = () => {
      if (v.task) out.push({ TaskListMarker: v.checked === true });
    };
    within("Item", () => {
      let first = true;
      const begin = () => {
        if (first) mark();
        first = false;
      };
      for (const token of v.tokens) {
        if (token.type === "checkbox" || token.type === "space") continue;
        if (token.type === "paragraph" || (token.type === "text" && loose)) {
          within("Paragraph", () => {
            begin();
            all((token as Tokens.Text).tokens);
          });
        } else {
          begin();
          one(token);
        }
      }
    });
  }
  all(marked.lexer(text, { gfm: true }));
  return out;
}
const NAMED: Record<string, string> = {
  amp: "&",
  lt: "<",
  gt: ">",
  quot: '"',
  apos: "'",
  nbsp: "\u{a0}",
  copy: "©",
  mdash: "—",
  ndash: "–",
  hellip: "…",
};
function decode(text: string): string {
  return text.replace(/&(?:#x([\da-f]+)|#(\d+)|(\w+));/gi, (all, hex, number, name) => {
    if (name) return NAMED[name] ?? all;
    const code = hex ? parseInt(hex, 16) : Number(number);
    return code > 0 && code <= 0x10ffff ? String.fromCodePoint(code) : "\u{fffd}";
  });
}
