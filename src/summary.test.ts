import { expect, test, vi } from "vitest";
import { defaultRules } from "./api";
import { executionRules, syncOutputSources } from "./summary";
import type { SourceFile, SourceSelection } from "./types";

test("sample import selects both sheets and creates their output without randomUUID", () => {
  const files: SourceFile[] = ["A", "B"].map(store => ({
    id: store,
    name: `门店${store}.csv`,
    size: 100,
    importedAt: "",
    storedPath: "",
    encoding: "UTF-8",
    sheets: [{ id: `${store}-sheet`, fileId: store, name: "CSV", rows: 7, width: 7, suggestedHeaderRow: 2, columns: [] }],
  }));
  const sources: SourceSelection[] = files.map(file => ({
    sheetId: file.sheets[0].id,
    enabled: true,
    headerRow: 2,
    sourceName: file.name,
  }));
  vi.stubGlobal("crypto", { getRandomValues: globalThis.crypto.getRandomValues.bind(globalThis.crypto) });
  try {
    const rules = syncOutputSources(defaultRules(), sources, files, new Set(sources.map(s => s.sheetId)), false);
    expect(rules.outputSheets).toHaveLength(1);
    const output = rules.outputSheets[0];
    expect(output.id).toMatch(/^[\da-f]{8}-[\da-f]{4}-4[\da-f]{3}-[89ab][\da-f]{3}-[\da-f]{12}$/);
    expect(executionRules(rules, files, output).sources).toEqual(sources);
  } finally {
    vi.unstubAllGlobals();
  }
});
