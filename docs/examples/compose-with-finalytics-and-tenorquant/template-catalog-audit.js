import { strategyTemplates } from "stratyx";

const templates = strategyTemplates();
const archetypes = [
  "agency_execution",
  "market_making",
  "proprietary_alpha",
  "machine_learning",
];
const speeds = ["hft", "mft", "lft"];

console.log(`Canonical templates: ${templates.length}`);
for (const arch of archetypes) {
  const cnt = templates.filter((t) => t.archetype === arch).length;
  console.log(`  archetype ${arch.padEnd(18, " ")}: ${cnt}`);
}
console.log(
  "  speeds " +
    speeds
      .map((sp) => {
        const cnt = templates.filter((t) => t.speed === sp).length;
        return `${sp.toUpperCase()}=${cnt}`;
      })
      .join(" "),
);
for (const idx of [0, 2, 5, 14]) {
  const t = templates[idx];
  console.log(
    `[${t.speed.toUpperCase()}] ${t.id.padEnd(34, " ")} ` +
      `params=${t.params.length} assets=${t.asset_classes.length}`,
  );
}
