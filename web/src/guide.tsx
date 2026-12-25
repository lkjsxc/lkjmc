import { t, type MessageId } from "./i18n";
import { bedrockEndpoint } from "./serverProfile";
import { CopyAddress } from "./ui";

const sections: [string, MessageId, MessageId[]][] = [
  [
    "join",
    "guide.join.title",
    ["guide.join.editions", "guide.join.java", "guide.join.bedrock"],
  ],
  [
    "worlds",
    "guide.worlds.title",
    ["guide.worlds.lobby", "guide.worlds.asleep", "guide.worlds.mods"],
  ],
  ["smp", "guide.smp.title", ["guide.smp.what", "guide.smp.keep"]],
  [
    "friends",
    "guide.friends.title",
    ["guide.friends.people", "guide.friends.teleport"],
  ],
  ["host", "guide.host.title", ["guide.host.what"]],
  ["help", "guide.help.title", ["guide.help.commands", "guide.help.language"]],
  ["about", "guide.about.title", ["guide.about.who", "guide.about.society"]],
];

/** The guide, readable before signing in: how to get in, how to get around and,
 * last, whose server this is. The game has a shorter one under /guide. */
export function Guide({ address }: { address?: string | null }) {
  return (
    <article className="guide">
      {sections.map(([id, title, lines]) => (
        <section key={id} aria-labelledby={"guide-" + id}>
          <h2 id={"guide-" + id}>{t(title)}</h2>
          {id === "join" && address && <CopyAddress value={address} />}
          {lines.map((line) => (
            <p key={line}>
              {line === "guide.join.bedrock" && address
                ? t("guide.join.bedrock_address", bedrockEndpoint(address))
                : t(line)}
            </p>
          ))}
        </section>
      ))}
    </article>
  );
}
