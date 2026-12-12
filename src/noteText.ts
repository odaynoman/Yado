//! A note is plain Markdown text; the editor shows it one line per block.

export type BlockType = "text" | "heading" | "bullet" | "todo";

export interface Block {
  type: BlockType;
  text: string;
  /** Only meaningful for a todo. */
  done: boolean;
}

const block = (type: BlockType, text: string, done = false): Block => ({ type, text, done });

export function parseLine(line: string): Block {
  let m = /^(?:- )?\[( |x|X)?\] ?(.*)$/.exec(line);
  if (m) return block("todo", m[2], (m[1] ?? " ").toLowerCase() === "x");
  if ((m = /^#{1,3} (.*)$/.exec(line))) return block("heading", m[1]);
  if ((m = /^[-*•] (.*)$/.exec(line))) return block("bullet", m[1]);
  return block("text", line);
}

export const parse = (text: string): Block[] => text.split(/\r?\n/).map(parseLine);

export function lineOf(b: Block): string {
  if (b.type === "todo") return `- [${b.done ? "x" : " "}] ${b.text}`;
  if (b.type === "heading") return `# ${b.text}`;
  if (b.type === "bullet") return `- ${b.text}`;
  return b.text;
}

export const serialize = (blocks: Block[]): string => blocks.map(lineOf).join("\n");
