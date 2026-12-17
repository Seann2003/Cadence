import {
  IconBrandClaude,
  IconBrandOpenai,
  IconCube,
  IconLetterK,
  IconRobot,
} from "@tabler/icons-react";

// Presentation only. The native registry supplies the list and capabilities.
const marks = new Map([
  ["codex", IconBrandOpenai],
  ["claude", IconBrandClaude],
  ["kimi", IconLetterK],
  ["cursor", IconCube],
]);
export function providerIcon(id: string) {
  return marks.get(id) ?? IconRobot;
}
export function ProviderIcon({ provider }: { provider: string }) {
  const Icon = providerIcon(provider);
  return <Icon />;
}
