import { useEffect, useState } from "react";
import { useApp } from "./App";
import { date, money, type Data } from "./api";
import { t, message } from "./i18n";
import { hostingActionReasons } from "./hostingStatus";
import {
  Card,
  CopyAddress,
  Empty,
  Icon,
  ModsTag,
  Status,
  SupersededTag,
} from "./ui";
import {
  bedrockEndpoint,
  categoryLabel,
  familyLabel,
  joinProfile,
  serverName,
  shownWorlds,
  versionRange,
} from "./serverProfile";

function JoinWorld({
  server,
  primary = false,
}: {
  server: Data;
  primary?: boolean;
}) {
  const { me, act, isWorking } = useApp();
  const projection = server.status;
  const identityReady =
    server.play?.identity_ready ??
    me.account.identities?.some((identity: Data) =>
      ["java", "bedrock"].includes(identity.issuer),
    );
  const session = server.play_session ?? server.play?.game_session;
  const proxyTravel = joinProfile(server).connectionMode === "proxy";
  const blocked = !proxyTravel || projection?.actions?.join?.allowed !== true;
  const pending = isWorking("server_join", { id: server.id });
  if (!identityReady) return null;
  if (!session) return null;
  return (
    <button
      className={primary ? "primary" : ""}
      disabled={!!blocked || pending}
      onClick={() => act("server_join", { id: server.id })}
    >
      {pending
        ? t("text.joining")
        : blocked
          ? t(
              (proxyTravel &&
                hostingActionReasons[projection?.actions?.join?.reason]) ||
                "text.connection_unavailable",
            )
          : projection?.game_state === "running"
            ? t("text.join_world")
            : t("text.wake_and_join")}

      <Icon name="arrow" />
    </button>
  );
}
/** What a player needs to know about a world's state. A world that failed to
 * start is its owner's problem; to a player it is simply unavailable. */
function WorldStatus({ world }: { world: Data }) {
  const state = world.status?.game_state ?? "unknown";
  return state === "error" && !world.can_manage ? (
    <span className="status status-unavailable">{t("text.unavailable")}</span>
  ) : (
    <Status value={state} />
  );
}
function playerCount(world: Data) {
  return world.status?.observation_fresh ? money(world.players) : "—";
}
function WorldTags({ world }: { world: Data }) {
  const profile = joinProfile(world);
  const range = versionRange(profile);
  const kind = familyLabel(profile.family);
  return (
    <div className="world-tags">
      <span className="tag">{profile.editions}</span>
      {range && <span className="tag">{range}</span>}
      {profile.family === "modded" && profile.loader ? (
        <span className="tag">{profile.loader}</span>
      ) : (
        kind && <span className="tag">{kind}</span>
      )}
      {/* "Modded" beside "Needs mods" says the same thing twice. */}
      {profile.category &&
        profile.category !== "other" &&
        !(profile.category === "modded" && profile.needsMods) && (
          <span className="tag">{categoryLabel(profile.category)}</span>
        )}
      {profile.needsMods && <ModsTag />}
    </div>
  );
}
/** Numbered steps for each edition that can join with this address. */
function JoinSteps({
  address,
  version,
  bedrock,
  lobbyWorld,
}: {
  address: string;
  version: string | null;
  bedrock: boolean;
  lobbyWorld?: string;
}) {
  return (
    <>
      <div className={bedrock ? "join-editions two" : "join-editions"}>
        <section>
          <h3>{t("join.java_title")}</h3>
          <ol className="join-steps">
            <li>
              {version
                ? t("join.java_step_open", { version })
                : t("join.java_step_open_any")}
            </li>
            <li>{t("join.java_step_add")}</li>
            <li>{t("join.java_step_paste")}</li>
          </ol>
        </section>
        {bedrock && (
          <section>
            <h3>{t("join.bedrock_title")}</h3>
            <ol className="join-steps">
              <li>{t("join.bedrock_step_add")}</li>
              <li>
                {t("join.bedrock_step_address", bedrockEndpoint(address))}
              </li>
              <li>{t("join.bedrock_step_join")}</li>
            </ol>
          </section>
        )}
      </div>
      {lobbyWorld && (
        <p className="join-hint">
          {t("join.lobby_step", { name: lobbyWorld })}
        </p>
      )}
    </>
  );
}
/** Exactly what a player needs to reach this world from Minecraft. */
export function JoinDetails({
  world,
  inGame,
}: {
  world: Data;
  inGame?: boolean;
}) {
  const { me, showToast } = useApp();
  const profile = joinProfile(world, me.game_address);
  const range = versionRange(profile);
  const loader = [profile.loader, profile.loaderVersion]
    .filter(Boolean)
    .join(" ");
  const pack =
    profile.modpack &&
    [profile.modpack.name, profile.modpack.version].filter(Boolean).join(" ");
  const asleep =
    world.status?.game_state === "stopped" &&
    profile.connectionMode === "proxy";
  return (
    <div className="join-details">
      {profile.address ? (
        <div className="join-address">
          <small>{t("join.address")}</small>
          <CopyAddress
            value={profile.address}
            size="large"
            primary
            label={t("text.copy_minecraft_address")}
            onCopied={() => showToast(message("text.server_address_copied"))}
          />
        </div>
      ) : (
        <p className="notice">{t("text.connection_details_unavailable")}</p>
      )}
      {profile.description && (
        <p className="world-description">{profile.description}</p>
      )}
      <dl className="details-list">
        <div>
          <dt>{t("text.edition")}</dt>
          <dd>{profile.bedrock ? "Java / Bedrock" : "Java"}</dd>
        </div>
        <div>
          <dt>{t("text.minecraft_version")}</dt>
          <dd>{range ?? "—"}</dd>
        </div>
        {profile.needsMods || profile.family === "modded" ? (
          <div>
            <dt>{t("text.mod_loader")}</dt>
            <dd>{loader || "—"}</dd>
          </div>
        ) : (
          <div>
            <dt>{t("join.mods")}</dt>
            <dd>{t("join.no_mods")}</dd>
          </div>
        )}
        {profile.modpack && (
          <div>
            <dt>{t("text.modpack")}</dt>
            <dd>
              {profile.modpack.link ? (
                <a
                  href={profile.modpack.link}
                  rel="noreferrer noopener"
                  target="_blank"
                >
                  {pack || t("text.get_the_modpack")}
                </a>
              ) : (
                pack
              )}
            </dd>
          </div>
        )}
      </dl>
      {!profile.address ? null : profile.needsMods ? (
        <>
          <p className="join-hint">{t("join.mods_lead")}</p>
          <ol className="join-steps">
            <li>
              {profile.loader && range
                ? t("text.install_0_for_minecraft_1", loader, range)
                : t("text.this_world_needs_a_modded_minecraft_client")}
            </li>
            <li>
              {profile.modpack ? (
                <>
                  {t("text.install_the_modpack")}{" "}
                  {profile.modpack.link && (
                    <a
                      href={profile.modpack.link}
                      rel="noreferrer noopener"
                      target="_blank"
                    >
                      {t("text.get_the_modpack")}
                    </a>
                  )}
                </>
              ) : (
                t(
                  "text.install_the_mods_this_world_uses_ask_the_owner_if_you_are_unsure",
                )
              )}
            </li>
            <li>
              {t(
                profile.connectionMode === "proxy"
                  ? "text.join_modded_proxy"
                  : "text.join_modded_direct",
              )}
            </li>
          </ol>
          <p className="join-hint">
            {profile.loader
              ? t("join.mods_launcher", { loader: profile.loader })
              : t("join.mods_launcher_any")}
          </p>
        </>
      ) : inGame && !profile.direct ? (
        <p className="join-hint">
          {t(
            "text.you_are_in_minecraft_now_use_the_button_above_to_travel_here",
          )}
        </p>
      ) : (
        <JoinSteps
          address={profile.address}
          version={range}
          bedrock={profile.bedrock}
          lobbyWorld={
            profile.connectionMode === "proxy" && world.kind !== "lobby"
              ? world.name
              : undefined
          }
        />
      )}
      {asleep && profile.address && (
        <p className="join-hint">{t("join.asleep_note")}</p>
      )}
    </div>
  );
}
/** How to reach the community from Minecraft; the address is the same for
 * every world because travel between worlds happens in game. */
function ConnectPanel({ play, worlds }: { play?: Data; worlds: Data[] }) {
  const { me, showToast } = useApp();
  const inGame = !!play?.game_session;
  const identityReady =
    play?.identity_ready ??
    me.account.identities?.some((identity: Data) =>
      ["java", "bedrock"].includes(identity.issuer),
    );
  const bedrock = worlds.some((world) => joinProfile(world).bedrock);
  return (
    <section className="connect-panel" aria-labelledby="connect-title">
      <div className="connect-head">
        <h2 id="connect-title">{t("text.how_to_join")}</h2>
        <span className="tag">{bedrock ? "Java · Bedrock" : "Java"}</span>
      </div>
      {me.game_address ? (
        <div className="join-address">
          <small>{t("join.address")}</small>
          <CopyAddress
            value={me.game_address}
            size="large"
            primary
            label={t("text.copy_minecraft_address")}
            onCopied={() => showToast(message("text.server_address_copied"))}
          />
        </div>
      ) : (
        <p className="notice">{t("text.connection_unavailable")}</p>
      )}
      {inGame ? (
        <p>
          {t("text.you_are_in_minecraft_now_choose_a_world_to_travel_there")}
        </p>
      ) : (
        <>
          {me.game_address && (
            <JoinSteps
              address={me.game_address}
              version={null}
              bedrock={bedrock}
            />
          )}
          <p className="link-hint">
            {identityReady ? (
              t("text.once_you_are_in_you_can_travel_between_worlds_from_here")
            ) : (
              <>
                {t(
                  "text.link_your_game_account_to_travel_between_worlds_from_here",
                )}{" "}
                <a href="#/account/linking">{t("text.link_a_game_account")}</a>
              </>
            )}
          </p>
        </>
      )}
    </section>
  );
}
export function PlayHub({ data }: { data: Data }) {
  const { act } = useApp();
  const { worlds } = shownWorlds<Data>(
    data.servers ?? [],
    data.play?.game_session?.server_id,
  );
  return (
    <div className="play-layout">
      <div className="play-main">
        <ConnectPanel play={data.play} worlds={worlds} />
        <a className="guide-link" href="#/guide">
          <div>
            <strong>{t("guide.link")}</strong>
            <small>{t("guide.link_hint")}</small>
          </div>
          <Icon name="arrow" />
        </a>
        <section aria-labelledby="play-worlds-title">
          <div className="section-title">
            <h2 id="play-worlds-title">{t("text.worlds")}</h2>
            {worlds.length > 0 && (
              <small>
                {t(
                  "text.0_online_now",
                  money(
                    worlds.filter((w) => w.status?.game_state === "running")
                      .length,
                  ),
                )}
              </small>
            )}
          </div>
          <Worlds data={data} />
        </section>
      </div>
      <div className="play-secondary">
        <Card
          title={t("text.friends")}
          action={
            <a href="#/people">
              {t("text.people_7db20897")}
              <Icon name="arrow" />
            </a>
          }
        >
          {data.friends?.length ? (
            <div className="presence-list">
              {data.friends.map((friend: Data) => (
                <a className="presence-person" href="#/people" key={friend.id}>
                  <span className="avatar">{friend.name.slice(0, 1)}</span>
                  <div>
                    <strong>{friend.name}</strong>
                    <small>{t("text.online_in_game")}</small>
                  </div>
                  <span className="presence-dot" />
                </a>
              ))}
            </div>
          ) : (
            <Empty>
              {t(
                "text.invite_a_friend_and_make_your_next_session_a_shared_one",
              )}
            </Empty>
          )}
        </Card>
        <Card
          title={t("text.invitations")}
          action={<a href="#/play/invitations">{t("text.view_all")}</a>}
        >
          {data.invitations?.length ? (
            <div className="list">
              {data.invitations.map((invite: Data) => (
                <div className="list-row" key={invite.id}>
                  <div>
                    <strong>{invite.sender_name}</strong>
                    <small>{t("text.invited_you_to_play_together")}</small>
                  </div>
                  <div className="actions">
                    <button
                      className="primary"
                      onClick={() =>
                        act("invite_respond", { id: invite.id, accept: true })
                      }
                    >
                      {t("text.accept")}
                    </button>
                    <button
                      className="quiet"
                      onClick={() =>
                        act("invite_respond", { id: invite.id, accept: false })
                      }
                    >
                      {t("text.decline")}
                    </button>
                  </div>
                </div>
              ))}
            </div>
          ) : (
            <Empty>
              {t(
                "text.no_invitations_waiting_your_next_adventure_is_up_to_you",
              )}
            </Empty>
          )}
        </Card>
      </div>
    </div>
  );
}
export function Worlds({ data }: { data: Data }) {
  const { worlds, official, closed } = shownWorlds<Data>(
    data.servers ?? [],
    data.play?.game_session?.server_id,
  );
  return (
    <>
      <div className="world-grid">
        {worlds.map((world) => (
          <a
            className={
              world.superseded ? "world-card superseded" : "world-card"
            }
            key={world.id}
            href={"#/worlds/" + world.id}
            aria-label={serverName(world)}
          >
            <div className="world-card-body">
              <div className="card-head">
                <h2>
                  {world.name}
                  {world.superseded && <SupersededTag />}
                </h2>
                <WorldStatus world={world} />
              </div>
              {/* A count only when it says something: not for a world
                  that is asleep, starting or unavailable. */}
              {["running", "unknown"].includes(
                world.status?.game_state ?? "unknown",
              ) && (
                <div className="world-meta">
                  <span>
                    {t("world.players_online", { count: playerCount(world) })}
                  </span>
                </div>
              )}
              {world.superseded && (
                <p className="superseded-note">
                  {t("server.superseded_note", { name: world.name })}
                </p>
              )}
              {joinProfile(world).description && (
                <p className="world-card-description">
                  {joinProfile(world).description}
                </p>
              )}
              <WorldTags world={world} />
            </div>
          </a>
        ))}
      </div>
      {!worlds.length && (
        <Empty>
          {t(
            official || closed
              ? "world.none_open"
              : "text.no_worlds_are_available_yet",
          )}
        </Empty>
      )}
      {official && (
        <p className="worlds-closed">
          <a href={"#/worlds/" + official.id}>
            {t("world.official_closed", { name: official.name })}
          </a>
        </p>
      )}
      {closed > 0 && (
        <p className="worlds-closed">
          {t("world.closed_count", { count: closed })}
        </p>
      )}
    </>
  );
}
export function WorldOverview({ data }: { data: Data }) {
  const { me } = useApp();
  const world = data.server;
  if (!world) return <Empty>{t("text.this_world_is_unavailable")}</Empty>;
  const inGame = !!data.play?.game_session;
  const travel = joinProfile(world).connectionMode === "proxy";
  const identityReady =
    data.play?.identity_ready ??
    me.account.identities?.some((identity: Data) =>
      ["java", "bedrock"].includes(identity.issuer),
    );
  const counted = !["stopped", "error"].includes(world.status?.game_state);
  return (
    <>
      {world.superseded && (
        <p className="superseded-note page-note">
          <SupersededTag />
          {t("server.superseded_note", { name: world.name })}
        </p>
      )}
      {((inGame && identityReady) || world.can_manage) && (
        <div className="world-actions actions">
          <JoinWorld server={{ ...world, play: data.play }} primary />
          {world.can_manage && (
            <a className="button quiet" href={"#/hosting/servers/" + world.id}>
              {t("text.hosting")}
            </a>
          )}
        </div>
      )}
      <div className="world-overview-grid">
        <Card title={t("text.how_to_join")}>
          <JoinDetails world={world} inGame={inGame} />
        </Card>
        <Card title={t("text.at_a_glance")}>
          <dl className="details-list">
            <div>
              <dt>{t("text.world_status")}</dt>
              <dd>
                <WorldStatus world={world} />
              </dd>
            </div>
            {counted && (
              <div>
                <dt>{t("text.players_online_ae9bb529")}</dt>
                <dd>{playerCount(world)}</dd>
              </div>
            )}
            {world.can_manage && (
              <div>
                <dt>{t("text.last_checked")}</dt>
                <dd>
                  {date(world.last_observed_at) || t("text.not_observed_yet")}
                </dd>
              </div>
            )}
          </dl>
        </Card>
        {world.kind === "official" && (
          <Card title={t("text.make_this_world_yours")}>
            <div className="task-links">
              <a href={"#/worlds/" + world.id + "/world"}>
                <Icon name="life" />
                <div>
                  <strong>{t("text.your_land_and_homes")}</strong>
                </div>
                <Icon name="arrow" />
              </a>
              <a href={"#/worlds/" + world.id + "/economy"}>
                <Icon name="market" />
                <div>
                  <strong>{t("text.wallet_and_market")}</strong>
                </div>
                <Icon name="arrow" />
              </a>
              <a href={"#/worlds/" + world.id + "/expeditions"}>
                <Icon name="adventure" />
                <div>
                  <strong>{t("text.end_expeditions")}</strong>
                </div>
                <Icon name="arrow" />
              </a>
            </div>
          </Card>
        )}
      </div>
      {/* Travelling from this page is an extra; the address works without it. */}
      {travel && !identityReady && (
        <p className="link-hint">
          {t("text.link_your_game_account_to_travel_between_worlds_from_here")}{" "}
          <a href="#/account/linking">{t("text.link_a_game_account")}</a>
        </p>
      )}
    </>
  );
}
export function WorldToolNavigation() {
  const { route } = useApp();
  const economy = route.path.includes("/economy");
  const tabs = economy
    ? [
        ["wallet", "text.wallet", "coins"],
        ["market", "text.market", "market"],
        ["storage", "text.storage", "stored-assets"],
        ["materials", "text.sell_materials", "materials"],
        ["history", "text.coin_history", "coin-history"],
      ]
    : [
        ["land", "text.protected_land", "land"],
        ["homes", "text.homes", "homes"],
        ["meetup", "text.meet_up", "meetup"],
        ["achievements", "text.achievements", "achievements"],
      ];
  return (
    <nav className="task-tabs" aria-label={t("text.world_tools")}>
      {tabs.map(([tab, label, section]) => (
        <a
          key={tab}
          href={
            "#/worlds/" +
            route.id +
            (economy ? "/economy" : "/world") +
            "?tab=" +
            tab
          }
          aria-current={route.section === section ? "page" : undefined}
        >
          {t(label)}
        </a>
      ))}
    </nav>
  );
}
export function PeopleNavigation() {
  const { route } = useApp();
  const group = route.path.split("/")[2] ?? "friends";
  return (
    <nav className="people-tabs" aria-label={t("text.people_groups")}>
      {[
        ["friends", "text.friends", "social"],
        ["teams", "text.teams", "teams"],
        ["parties", "text.party", "parties"],
      ].map(([id, label, icon]) => (
        <a
          href={"#/people/" + id}
          key={id}
          aria-current={group === id ? "page" : undefined}
        >
          <Icon name={icon} />
          {t(label)}
        </a>
      ))}
    </nav>
  );
}
export function Expeditions({ data }: { data: Data }) {
  const { open, act, isWorking, route, me } = useApp();
  const base = "#/worlds/" + route.id + "/expeditions";
  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 30000);
    return () => clearInterval(timer);
  }, []);
  const entries: Data[] = data.expedition
    ? [data.expedition]
    : (data.expeditions ?? []);
  const overview = route.section === "expeditions";
  const preparation = data.preparation;
  const participants: Data[] = preparation?.participants ?? [];
  const ownReadiness = participants.find(
    (participant) => participant.account_id === me.account.id,
  );
  const participantReason = (participant: Data) =>
    participant.occupied
      ? "text.finish_the_current_expedition_first"
      : !participant.online
        ? "text.must_be_online_in_smp"
        : participant.in_combat
          ? "text.wait_until_combat_ends"
          : !participant.ready
            ? "text.consent_needed"
            : "text.ready_for_expedition";
  const current = entries.filter(
    (entry) =>
      !["closed", "refunded", "cancelled", "failed"].includes(entry.state),
  );
  const journal = entries.filter((entry) =>
    ["closed", "refunded", "cancelled", "failed"].includes(entry.state),
  );
  const cost = data.cost;
  const duration = Number(data.duration_seconds);
  const configured =
    cost &&
    Number.isFinite(Number(cost.coins)) &&
    Number.isFinite(Number(cost.ender_eyes)) &&
    duration > 0;
  const canPrepare = configured && preparation?.can_prepare === true;
  const blockedParticipant = participants.find(
    (participant) =>
      participantReason(participant) !== "text.ready_for_expedition",
  );
  const preparationReason = !preparation
    ? "text.checking_availability"
    : !preparation.is_leader
      ? "text.ask_your_party_leader_to_prepare_this_expedition"
      : blockedParticipant
        ? participantReason(blockedParticipant)
        : Number(preparation.available_coins) < Number(cost?.coins)
          ? "text.more_coins_needed"
          : "text.unavailable";
  const row = (entry: Data) => (
    <article
      className={
        route.section === "detail"
          ? "expedition-entry"
          : "expedition-entry linked-row"
      }
      key={entry.id}
    >
      <div className="card-head">
        <div>
          <span className="pill violet">{t("text.end_expedition")}</span>
          <h3>
            {entry.participants
              ?.map((participant: Data) => participant.name)
              .join(", ") || t("text.your_expedition")}
          </h3>
        </div>
        <Status value={entry.state} />
      </div>
      <dl className="details-list">
        {entry.expires_at && (
          <div>
            <dt>{t("text.world_closes")}</dt>
            <dd>
              {date(entry.expires_at)}
              {entry.state === "active" && (
                <small>
                  {t(
                    "text.0_minutes_remaining",
                    Math.max(
                      0,
                      Math.ceil((Date.parse(entry.expires_at) - now) / 60000),
                    ),
                  )}
                </small>
              )}
            </dd>
          </div>
        )}
        <div>
          <dt>{t("text.prepared")}</dt>
          <dd>{date(entry.created_at)}</dd>
        </div>
      </dl>
      <div className="actions">
        {route.section !== "detail" && (
          <a className="button quiet row-link" href={base + "/" + entry.id}>
            {t("text.view_details")}
          </a>
        )}
        {entry.can_enter && (
          <button
            className="primary"
            disabled={isWorking("expedition_enter", { id: entry.id })}
            onClick={() => act("expedition_enter", { id: entry.id })}
          >
            {t("text.enter_expedition")}
          </button>
        )}
        {entry.can_return && (
          <button
            disabled={isWorking("expedition_return", { id: entry.id })}
            onClick={() => act("expedition_return", { id: entry.id })}
          >
            {t("text.return_to_survival")}
          </button>
        )}
        {entry.can_cancel && (
          <button
            className="quiet"
            onClick={() =>
              open({
                title: message("text.cancel_expedition_preparation"),
                type: "expedition_cancel",
                values: { id: entry.id },
                note: () => (
                  <p>
                    {t(
                      "text.reserved_coins_are_released_reserved_items_return_to_st_497815c001",
                    )}
                  </p>
                ),
                submit: message("text.cancel_and_refund"),
              })
            }
          >
            {t("text.cancel_preparation")}
          </button>
        )}
        {entry.can_receive && (
          <button
            onClick={() => act("asset_receive", { id: entry.material_asset })}
          >
            {t("text.collect_returned_items")}
          </button>
        )}
      </div>
    </article>
  );
  return (
    <>
      {overview && (
        <section className="card expedition-setup">
          <div>
            {configured ? (
              <div className="expedition-requirements">
                <div>
                  <strong>{money(cost.coins)}</strong>
                  <span>{t("text.coins_62f014cb")}</span>
                </div>
                <div>
                  <strong>{money(cost.ender_eyes)}</strong>
                  <span>{t("text.eyes_of_ender")}</span>
                </div>
                <div>
                  <strong>{money(duration / 3600)}</strong>
                  <span>{t("text.hours_after_opening")}</span>
                </div>
              </div>
            ) : (
              <p className="notice">
                {t(
                  "text.expedition_requirements_are_unavailable_try_again_once_a49dd28615",
                )}
              </p>
            )}
            {preparation && (
              <div className="expedition-preparation">
                <h3>{t("text.party_readiness")}</h3>
                <p>
                  {t(
                    "text.available_0_coins",
                    money(preparation.available_coins),
                  )}
                </p>
                <ul className="preparation-roster">
                  {participants.map((participant) => (
                    <li key={participant.account_id ?? participant.name}>
                      <strong>{participant.name}</strong>
                      <span
                        className={
                          participantReason(participant) ===
                          "text.ready_for_expedition"
                            ? "ready"
                            : "muted"
                        }
                      >
                        {t(participantReason(participant))}
                      </span>
                    </li>
                  ))}
                </ul>
                {preparation.party_id && ownReadiness && (
                  <button
                    disabled={isWorking("party_ready", {
                      party: preparation.party_id,
                      ready: !ownReadiness.ready,
                    })}
                    onClick={() =>
                      act("party_ready", {
                        party: preparation.party_id,
                        ready: !ownReadiness.ready,
                      })
                    }
                  >
                    {ownReadiness.ready
                      ? t("text.cancel_ready_status")
                      : t("text.ready")}
                  </button>
                )}
              </div>
            )}
            {configured && !canPrepare && (
              <p className="notice preparation-reason" role="status">
                {t(preparationReason)}
              </p>
            )}
            <button
              className="primary violet"
              disabled={!canPrepare || isWorking("expedition_prepare")}
              onClick={() =>
                open({
                  title: message("text.prepare_an_end_expedition"),
                  type: "expedition_prepare",
                  note: () => (
                    <div>
                      <p>
                        {t(
                          "text.reserve_0_coins_and_1_eyes_of_ender_every_party_member_02a73e96e1",
                          money(cost.coins),
                          money(cost.ender_eyes),
                        )}
                      </p>
                      <p>
                        {t(
                          "text.the_participant_list_locks_when_preparation_starts_the_2ebd0e5b24",
                          money(duration / 3600),
                        )}
                      </p>
                      <p>
                        {t(
                          "text.cancelling_before_opening_or_a_failed_start_refunds_the_567f5e6471",
                        )}
                      </p>
                    </div>
                  ),
                  submit: message("text.reserve_and_prepare"),
                })
              }
            >
              {t("text.prepare_expedition")}
              <Icon name="arrow" />
            </button>
          </div>
        </section>
      )}
      {overview ? (
        <>
          <Card title={t("text.current_expeditions")}>
            {current.length ? (
              current.map(row)
            ) : (
              <Empty>
                {t(
                  "text.no_expedition_is_underway_prepare_one_when_you_are_ready",
                )}
              </Empty>
            )}
          </Card>
          <Card
            title={t("text.expedition_journal")}
            action={
              <a className="button quiet" href={base + "/journal"}>
                {t("text.view_details")}
              </a>
            }
          >
            {journal.length ? (
              journal.slice(0, 5).map(row)
            ) : (
              <Empty>
                {t("text.your_completed_expeditions_will_appear_here")}
              </Empty>
            )}
          </Card>
        </>
      ) : (
        <>
          <a className="button quiet" href={base}>
            {t("text.expeditions")}
          </a>
          <Card
            title={t(
              route.section === "detail"
                ? "text.end_expedition"
                : "text.expedition_journal",
            )}
          >
            {entries.length ? (
              entries.map(row)
            ) : (
              <Empty>
                {t("text.your_completed_expeditions_will_appear_here")}
              </Empty>
            )}
          </Card>
        </>
      )}
    </>
  );
}
