package com.lkjsxc.lkjmc.proxy;

import com.google.gson.*;
import com.google.inject.Inject;
import com.lkjsxc.lkjmc.common.*;
import com.velocitypowered.api.command.CommandManager;
import com.velocitypowered.api.command.SimpleCommand;
import com.velocitypowered.api.event.*;
import com.velocitypowered.api.event.command.CommandExecuteEvent;
import com.velocitypowered.api.event.connection.*;
import com.velocitypowered.api.event.player.*;
import com.velocitypowered.api.event.proxy.*;
import com.velocitypowered.api.plugin.*;
import com.velocitypowered.api.plugin.annotation.DataDirectory;
import com.velocitypowered.api.proxy.*;
import com.velocitypowered.api.proxy.messages.*;
import com.velocitypowered.api.proxy.server.*;
import java.net.*;
import java.nio.file.*;
import java.time.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.concurrent.atomic.AtomicBoolean;
import net.kyori.adventure.text.Component;
import org.geysermc.floodgate.api.FloodgateApi;
import org.slf4j.Logger;

@Plugin(
    id = "lkjmc",
    name = "lkjmc",
    version = "0.1.0",
    dependencies = {
      @Dependency(id = "floodgate", optional = true),
      @Dependency(id = "viaversion", optional = true),
      @Dependency(id = "ambassador", optional = true)
    })
public final class LkjmcProxy {
  /** The wording must not hold a message back for long when Core is slow. */
  private static final Duration LANGUAGE_WAIT = Duration.ofSeconds(5);

  private final ProxyServer proxy;
  private final Logger log;
  private final Path directory;
  private final ExecutorService io = Executors.newVirtualThreadPerTaskExecutor();
  private final ScheduledExecutorService timers = Executors.newScheduledThreadPool(3);
  private final ConcurrentMap<UUID, Session> sessions = new ConcurrentHashMap<>();
  private final Languages languages = new Languages();
  private final ConcurrentMap<UUID, JsonObject> servers = new ConcurrentHashMap<>();
  private final Set<UUID> working = ConcurrentHashMap.newKeySet();
  private final ConcurrentMap<UUID, Departure> departures = new ConcurrentHashMap<>();
  private final MinecraftChannelIdentifier channel =
      MinecraftChannelIdentifier.from(SignedBridge.CHANNEL);
  private CoreClient core;
  private SignedBridge bridge;
  private Journal receipts;
  private UUID lobby;
  private volatile SocietyRoute society;

  /** Forced hosts from config.json: typed host name to a world ID (or world name). */
  private volatile Map<String, String> hosts = Map.of();

  private boolean offlineFixture;
  private volatile long projectionContact;
  private volatile boolean ready;

  @Inject
  public LkjmcProxy(ProxyServer proxy, Logger log, @DataDirectory Path directory) {
    this.proxy = proxy;
    this.log = log;
    this.directory = directory;
  }

  @Subscribe
  public void ping(ProxyPingEvent event) {
    // Unauthenticated status requests may advertise only public forced-host worlds.
    event
        .getConnection()
        .getRawVirtualHost()
        .flatMap(host -> Hosts.resolve(host, hosts))
        .flatMap(this::hostMotd)
        .ifPresent(
            motd ->
                event.setPing(
                    event.getPing().asBuilder().description(Component.text(motd)).build()));
  }

  private Optional<String> hostMotd(String target) {
    for (JsonObject server : servers.values())
      if ("public".equals(CoreClient.string(server, "visibility", ""))
          && (target.equals(server.get("id").getAsString())
              || target.equalsIgnoreCase(CoreClient.string(server, "name", ""))))
        return Optional.of(Tone.BRAND + " - " + CoreClient.string(server, "name", ""));
    return Optional.empty();
  }

  @Subscribe
  public EventTask initialize(ProxyInitializeEvent event) {
    return EventTask.async(
        () -> {
          try {
            JsonObject config =
                JsonParser.parseString(Files.readString(directory.resolve("config.json")))
                    .getAsJsonObject();
            core =
                new CoreClient(
                    URI.create(config.get("core_url").getAsString()),
                    Path.of(config.get("credential_file").getAsString()));
            bridge = new SignedBridge(Path.of(config.get("departure_key_file").getAsString()));
            receipts = new Journal(directory.resolve("job-receipts"));
            lobby = CoreClient.uuid(config, "lobby_id");
            if (config.has("hosts") && config.get("hosts").isJsonObject()) {
              Map<String, String> configured = new LinkedHashMap<>();
              config
                  .getAsJsonObject("hosts")
                  .entrySet()
                  .forEach(
                      e -> configured.put(Hosts.normalize(e.getKey()), e.getValue().getAsString()));
              hosts = Map.copyOf(configured);
            }
            if (config.has("society")) {
              var route = SocietyRoute.configured(proxy, config.getAsJsonObject("society"));
              if (hosts.containsKey(route.host()))
                throw new IllegalArgumentException("Conflicting Society forced host");
              society = route;
              timers.scheduleWithFixedDelay(
                  () -> {
                    try {
                      route.enforce(proxy.getAllPlayers());
                    } catch (RuntimeException failure) {
                      log.warn("Society membership check awaits retry");
                    }
                  },
                  1,
                  1,
                  TimeUnit.SECONDS);
            }
            refresh();
            if (!proxy.getConfiguration().isOnlineMode() && !offlineFixture)
              throw new IllegalStateException(
                  "Public proxies must authenticate Java accounts in online mode");
            if (proxy.getPluginManager().isLoaded("floodgate")) {
              var links = FloodgateApi.getInstance().getPlayerLink();
              if (!links.isEnabled() || !links.getName().equals("lkjmc") || links.isAllowLinking())
                throw new IllegalStateException(
                    "Floodgate must use the read-only lkjmc local linking extension");
            }
            proxy.getChannelRegistrar().register(channel);
            registerCommands();
            ready = true;
            timers.scheduleWithFixedDelay(
                () -> {
                  try {
                    refresh();
                  } catch (Exception e) {
                    log.warn("Registry awaits retry: {}", e.getMessage());
                  }
                },
                2,
                5,
                TimeUnit.SECONDS);
            timers.scheduleWithFixedDelay(this::heartbeatAll, 1, 10, TimeUnit.SECONDS);
            timers.scheduleWithFixedDelay(this::paintBars, 2, 2, TimeUnit.SECONDS);
            timers.scheduleWithFixedDelay(this::poll, 1, 1, TimeUnit.SECONDS);
            log.info("lkjmc proxy ready; authenticated accounts start in lobby {}", lobby);
          } catch (Exception e) {
            log.error("Cannot initialize lkjmc proxy", e);
            proxy.shutdown(
                Chat.screen(
                    Tone.BRAND,
                    Messages.text("en", "text.the_connection_service_could_not_be_prepared")));
          }
        });
  }

  private void refresh() throws Exception {
    long asked = languages.ask();
    JsonObject projection = core.get("/internal/v1/projection");
    if (!projection.get("role").getAsString().equals("proxy"))
      throw new IllegalStateException("Wrong service role");
    offlineFixture =
        Boolean.getBoolean("lkjmc.testOffline") && projection.get("development").getAsBoolean();
    Set<UUID> active = new HashSet<>();
    for (JsonElement item : projection.getAsJsonArray("servers")) {
      JsonObject data = item.getAsJsonObject();
      UUID id = CoreClient.uuid(data, "id");
      active.add(id);
      servers.put(id, data);
      String address = CoreClient.string(data, "address", "");
      if (address.isEmpty()) continue;
      URI uri = URI.create("tcp://" + address);
      if (uri.getHost() == null
          || uri.getPort() < 1
          || uri.getPort() > 65535
          || uri.getUserInfo() != null
          || !uri.getPath().isEmpty())
        throw new IllegalArgumentException("Invalid backend address");
      ServerInfo info =
          new ServerInfo(name(id), new InetSocketAddress(uri.getHost(), uri.getPort()));
      Optional<RegisteredServer> old = proxy.getServer(name(id));
      if (old.isPresent() && !old.get().getServerInfo().getAddress().equals(info.getAddress()))
        proxy.unregisterServer(old.get().getServerInfo());
      if (proxy.getServer(name(id)).isEmpty()) proxy.registerServer(info);
    }
    for (UUID id : List.copyOf(servers.keySet()))
      if (!active.contains(id)) {
        servers.remove(id);
        proxy.getServer(name(id)).ifPresent(s -> proxy.unregisterServer(s.getServerInfo()));
      }
    Set<UUID> connected = new HashSet<>();
    for (JsonElement value : projection.getAsJsonArray("sessions")) {
      JsonObject account = value.getAsJsonObject();
      UUID nativeId = CoreClient.uuid(account, "native_uuid");
      connected.add(nativeId);
      languages.learn(nativeId, CoreClient.string(account, "language", "en"), asked);
    }
    // A player who logged in while this projection was under way is not in it yet.
    connected.addAll(sessions.keySet());
    languages.retain(connected);
    projectionContact = System.nanoTime();
  }

  private boolean societyPlayer(Player player) {
    return society != null && society.selected(player);
  }

  private boolean privateFixture(Player player) {
    return offlineFixture
        && proxy.getBoundAddress() != null
        && proxy.getBoundAddress().getAddress().isLoopbackAddress()
        && player.getRemoteAddress().getAddress().isLoopbackAddress();
  }

  @Subscribe(priority = -32000)
  public EventTask login(LoginEvent event) {
    return EventTask.async(
        () -> {
          if (!event.getResult().isAllowed()) return;
          Player player = event.getPlayer();
          try {
            if (societyPlayer(player)) {
              if (!ready
                  || !society.permits(player)
                  || (proxy.getPluginManager().isLoaded("floodgate")
                      && FloodgateApi.getInstance().getPlayer(player.getUniqueId()) != null))
                event.setResult(ResultedEvent.ComponentResult.denied(SocietyRoute.DENIED));
              return;
            }
            if (!ready || System.nanoTime() - projectionContact > TimeUnit.SECONDS.toNanos(30))
              throw new IllegalArgumentException(
                  com.lkjsxc.lkjmc.common.SystemMessage.of(
                          "text.the_connection_service_is_starting_wait_a_moment_and_reconnect")
                      .toString());
            String issuer = "java",
                subject = player.getUniqueId().toString(),
                display = player.getUsername();
            var floodgate =
                proxy.getPluginManager().isLoaded("floodgate")
                    ? FloodgateApi.getInstance().getPlayer(player.getUniqueId())
                    : null;
            if (floodgate != null) {
              issuer = "bedrock";
              subject = floodgate.getXuid();
              display = floodgate.getUsername();
            } else if (!player.isOnlineMode() && !privateFixture(player))
              throw new IllegalArgumentException(
                  com.lkjsxc.lkjmc.common.SystemMessage.of(
                          "text.your_java_account_must_be_authenticated")
                      .toString());
            long asked = languages.ask();
            JsonObject result =
                core.post(
                    "/internal/v1/game/connect",
                    CoreClient.object(
                        "issuer",
                        issuer,
                        "subject",
                        subject,
                        "display_name",
                        display,
                        "native_uuid",
                        player.getUniqueId(),
                        "session_id",
                        UUID.randomUUID()));
            Session session = new Session(player, result);
            session.typedHost = Hosts.normalize(player.getRawVirtualHost().orElse(""));
            session.hostTarget = Hosts.resolve(session.typedHost, hosts).orElse(null);
            boolean first = sessions.putIfAbsent(player.getUniqueId(), session) == null;
            languages.learn(
                player.getUniqueId(), CoreClient.string(result, "language", "en"), asked);
            if (!first) {
              core.post("/internal/v1/game/disconnect", session.body(null));
              throw new IllegalArgumentException(
                  com.lkjsxc.lkjmc.common.SystemMessage.of("text.this_account_is_already_connected")
                      .toString());
            }
          } catch (Exception e) {
            // Core answers 403 only for an account that may not play (banned or merged away).
            String encoded =
                e instanceof CoreClient.CoreFailure failure && failure.status == 403
                    ? SystemMessage.of("game.screen.blocked").toString()
                    : message(e);
            event.setResult(
                ResultedEvent.ComponentResult.denied(
                    refused(event.getPlayer(), SystemMessage.decode(encoded))));
          }
        });
  }

  @Subscribe(priority = -32000)
  public EventTask initial(PlayerChooseInitialServerEvent event) {
    return EventTask.async(
        () -> {
          Player player = event.getPlayer();
          if (societyPlayer(player)) {
            if (ready && society.permits(player)) event.setInitialServer(society.server());
            else player.disconnect(SocietyRoute.DENIED);
            return;
          }
          Session s = session(player);
          try {
            if (!ready || s == null) throw new IllegalStateException("Proxy not ready");
            UUID destination = lobby;
            // Resolve only visible worlds. Core rechecks authorization at ServerPreConnectEvent.
            if (s.hostTarget != null) {
              var selected = JoinPolicy.moddedInitialTarget(s.hostTarget, worlds(s, true));
              if (selected.isPresent()) {
                Directory.Entry world = selected.get();
                if (CoreClient.string(s.data, "client", "java").equals("bedrock")) {
                  player.disconnect(
                      refused(player, SystemMessage.of("game.modded.bedrock", world.name())));
                  return;
                }
                destination = UUID.fromString(world.id());
                s.initialTarget = destination;
                s.hostTarget = null;
              }
            }
            RegisteredServer target = proxy.getServer(name(destination)).orElseThrow();
            event.setInitialServer(target);
          } catch (Exception e) {
            player.disconnect(
                refused(
                    player, SystemMessage.of("text.the_lobby_is_unavailable_please_reconnect")));
          }
        });
  }

  @Subscribe(priority = -32000)
  public EventTask connecting(ServerPreConnectEvent event) {
    return EventTask.async(
        () -> {
          if (!event.getResult().isAllowed()) return;
          Player player = event.getPlayer();
          if (societyPlayer(player)) {
            if (!ready
                || !society.permits(player)
                || player.getCurrentServer().isPresent()
                || event.getResult().getServer().orElse(null) != society.server()) {
              event.setResult(ServerPreConnectEvent.ServerResult.denied());
              player.disconnect(SocietyRoute.DENIED);
            } else if (!society.running()) {
              event.setResult(ServerPreConnectEvent.ServerResult.denied());
              player.disconnect(SocietyRoute.STOPPED);
            }
            return;
          }
          Session session = session(event.getPlayer());
          JoinAttempt connectingAttempt = null;
          try {
            if (session == null)
              throw new IllegalArgumentException(
                  com.lkjsxc.lkjmc.common.SystemMessage.of(
                          "text.your_identity_has_not_been_verified_yet")
                      .toString());
            RegisteredServer target = event.getResult().getServer().orElseThrow();
            UUID id = id(target);
            if (session.serverId == null && !id.equals(lobby) && !id.equals(session.initialTarget))
              throw new IllegalArgumentException(
                  com.lkjsxc.lkjmc.common.SystemMessage.of("text.connect_to_the_lobby_first")
                      .toString());
            boolean recovery = id.equals(lobby) && session.recoveryLobby.getAndSet(false);
            JsonObject request = session.body(id);
            request.addProperty("recovery", recovery);
            JoinAttempt attempt = session.join;
            if (attempt != null && id.equals(attempt.target) && !recovery) {
              connectingAttempt = attempt;
              if (attempt.expired || session(event.getPlayer()) != session)
                throw new IllegalArgumentException(
                    com.lkjsxc.lkjmc.common.SystemMessage.of(
                            "text.this_travel_request_has_ended_choose_a_destination_again")
                        .toString());
              request = joinBody(attempt.job, "connect");
            }
            JsonObject route = core.post("/internal/v1/game/route", request);
            if (!route.get("ready").getAsBoolean()) {
              if (session.serverId == null && id.equals(session.initialTarget))
                throw new IllegalArgumentException(
                    SystemMessage.of("game.modded.starting").toString());
              if (connectingAttempt == null
                  && !recovery
                  && session.serverId != null
                  && session(event.getPlayer()) == session) {
                // A normal /server or another plugin's first connection attempt
                // must retain the user's destination after waking it. Reject only
                // this premature socket; the existing durable travel path owns
                // readiness, session fencing, cancellation and observed arrival.
                event.setResult(ServerPreConnectEvent.ServerResult.denied());
                submitJoin(event.getPlayer(), id);
                return;
              }
              throw new IllegalArgumentException(
                  com.lkjsxc.lkjmc.common.SystemMessage.of(
                          "text.the_server_is_starting_please_wait_in_the_lobby")
                      .toString());
            }
            // Verify the live protocol after authorization and readiness. A sleeping
            // destination must first receive its durable wake request.
            JsonObject listed = servers.get(id);
            Boolean translated = ProtocolGate.translatedPath(proxy, event.getPlayer(), target);
            if (Boolean.FALSE.equals(translated))
              throw new IllegalArgumentException(
                  SystemMessage.of(
                          "game.version.use_target",
                          listed == null
                              ? target.getServerInfo().getName()
                              : CoreClient.string(listed, "version", "unknown"))
                      .toString());
            if (translated == null
                && listed != null
                && !CoreClient.string(session.data, "client", "java").equals("bedrock")
                && listed.has("listing")
                && listed.get("listing").isJsonObject()) {
              String minimum =
                  CoreClient.string(listed.getAsJsonObject("listing"), "min_version", "");
              if (!minimum.isEmpty()
                  && !VersionGate.atLeast(clientVersion(event.getPlayer()), minimum))
                throw new IllegalArgumentException(
                    SystemMessage.of(
                            "game.version.too_old",
                            minimum,
                            String.valueOf(clientVersion(event.getPlayer())))
                        .toString());
            }
            JsonObject previous = session.serverId == null ? null : servers.get(session.serverId);
            if (!recovery
                && previous != null
                && previous.get("kind").getAsString().equals("official")
                && !id.equals(session.serverId)) gate(session, id);
            if (attempt != null && id.equals(attempt.target) && !recovery) {
              // The save handshake is asynchronous. Revalidate the same request after it.
              if (attempt.expired
                  || session(event.getPlayer()) != session
                  || !CoreClient.string(joinRoute(session, attempt.job, "connect"), "state", "")
                      .equals("leased"))
                throw new IllegalArgumentException(
                    com.lkjsxc.lkjmc.common.SystemMessage.of(
                            "text.this_travel_request_has_ended_choose_a_destination_again")
                        .toString());
            }
          } catch (Exception e) {
            release(session);
            String encoded = message(e);
            if (connectingAttempt != null
                && session(event.getPlayer()) == session
                && session.join == connectingAttempt
                && !connectingAttempt.expired)
              connectingAttempt.rejection = SystemMessage.decode(encoded);
            event.setResult(ServerPreConnectEvent.ServerResult.denied());
            if (session != null && session.serverId == null && session.initialTarget != null)
              event
                  .getPlayer()
                  .disconnect(refused(event.getPlayer(), SystemMessage.decode(encoded)));
            else {
              currentLanguage(event.getPlayer());
              tell(event.getPlayer(), encoded);
            }
          }
        });
  }

  private void gate(Session session, UUID destination) throws Exception {
    ServerConnection current = session.player.getCurrentServer().orElseThrow();
    UUID nonce = UUID.randomUUID();
    JsonObject body =
        CoreClient.object(
            "op",
            "prepare",
            "nonce",
            nonce,
            "native_uuid",
            session.player.getUniqueId(),
            "session_id",
            session.data.get("session_id").getAsString(),
            "destination",
            destination,
            "expires_at",
            System.currentTimeMillis() + 15_000);
    Departure waiting = new Departure(session, session.serverId, new CompletableFuture<>());
    departures.put(nonce, waiting);
    session.departure = body;
    try {
      if (!current.sendPluginMessage(channel, bridge.encode(body)))
        throw new IllegalStateException(
            com.lkjsxc.lkjmc.common.SystemMessage.of(
                    "text.the_pre_transfer_save_check_could_not_be_sent")
                .toString());
      JsonObject response = waiting.response.get(5, TimeUnit.SECONDS);
      if (!response.get("allowed").getAsBoolean())
        throw new IllegalArgumentException(
            (response.has("reason") && !response.get("reason").isJsonNull()
                    ? SystemMessage.parse(response.get("reason"))
                    : SystemMessage.of("text.you_cannot_transfer_right_now"))
                .toString());
    } catch (Exception e) {
      release(session);
      throw e;
    } finally {
      departures.remove(nonce);
    }
  }

  @Subscribe
  public void bridge(PluginMessageEvent event) {
    if (!event.getIdentifier().equals(channel)) return;
    event.setResult(PluginMessageEvent.ForwardResult.handled());
    if (!(event.getSource() instanceof ServerConnection backend)
        || !(event.getTarget() instanceof Player player)) return;
    try {
      JsonObject value = bridge.decode(event.getData());
      if (value.get("op").getAsString().equals("directory")) {
        if (CoreClient.uuid(value, "native_uuid").equals(player.getUniqueId())) {
          String district = CoreClient.string(value, "district", "");
          io.execute(
              () -> directory(player, Directory.DISTRICTS.contains(district) ? district : null));
        }
        return;
      }
      Departure waiting = departures.get(CoreClient.uuid(value, "nonce"));
      if (waiting != null
          && waiting.session.player == player
          && id(backend.getServer()).equals(waiting.source)
          && CoreClient.uuid(value, "native_uuid").equals(player.getUniqueId())
          && value.get("op").getAsString().equals("result")) waiting.response.complete(value);
    } catch (Exception e) {
      log.warn("Rejected departure response: {}", e.getMessage());
    }
  }

  @Subscribe
  public void backendFailure(KickedFromServerEvent event) {
    if (societyPlayer(event.getPlayer())) {
      // A ban or a manual kick has its own reason; only a silent loss means the server stopped.
      event.setResult(
          KickedFromServerEvent.DisconnectPlayer.create(
              event.getServerKickReason().orElse(SocietyRoute.STOPPED)));
      return;
    }
    Session session = session(event.getPlayer());
    if (session == null) return;
    try {
      Player player = event.getPlayer();
      UUID failed = id(event.getServer());
      Component reason = Chat.quoted(event.getServerKickReason().orElse(null));
      if (failed.equals(lobby)) {
        // Nowhere else to stand. Keep a reason the lobby gave; otherwise say what to do.
        if (reason == null && !event.kickedDuringServerConnect())
          event.setResult(
              KickedFromServerEvent.DisconnectPlayer.create(
                  screen(player, SystemMessage.of("game.screen.lobby_down"))));
        return;
      }
      // Keep the loader's own mismatch reason and never send this profile through a vanilla lobby.
      if (failed.equals(session.initialTarget)) {
        event.setResult(
            KickedFromServerEvent.DisconnectPlayer.create(
                event
                    .getServerKickReason()
                    .orElse(screen(player, SystemMessage.of("game.modded.reconnect")))));
        return;
      }
      RegisteredServer target = proxy.getServer(name(lobby)).orElse(null);
      if (target == null) return;
      session.recoveryLobby.set(true);
      session.bar = null;
      event.setResult(
          KickedFromServerEvent.RedirectPlayer.create(
              target,
              Notices.fallback(
                  language(player), worldName(failed), shown(session, failed) ? null : reason)));
    } catch (Exception e) {
      log.warn("Cannot recover backend connection: {}", e.getMessage());
    }
  }

  /** True when the world's own refusal text was already put in chat for this attempt. */
  private static boolean shown(Session session, UUID world) {
    JoinAttempt attempt = session.join;
    return attempt != null && world.equals(attempt.target) && attempt.reasonShown.getAndSet(true);
  }

  private String worldName(UUID id) {
    JsonObject server = servers.get(id);
    return id.equals(lobby) || server == null ? "" : CoreClient.string(server, "name", "");
  }

  @Subscribe
  public EventTask connected(ServerConnectedEvent event) {
    return EventTask.async(
        () -> {
          if (societyPlayer(event.getPlayer())) {
            if (!ready
                || event.getServer() != society.server()
                || !society.permits(event.getPlayer()))
              event.getPlayer().disconnect(SocietyRoute.DENIED);
            return;
          }
          Session session = session(event.getPlayer());
          if (session == null) {
            event
                .getPlayer()
                .disconnect(screen(event.getPlayer(), "text.connection_verification_was_lost"));
            return;
          }
          try {
            if (session.player.getCurrentServer().isPresent()
                && !session.player.getCurrentServer().get().getServer().equals(event.getServer()))
              return;
            JoinAttempt attempt = session.join;
            UUID destination = id(event.getServer());
            synchronized (session.abandoned) {
              session.abandoned.values().removeIf(expiry -> expiry < System.nanoTime());
            }
            if (!destination.equals(lobby)
                && (session.abandoned.containsKey(destination)
                    || attempt != null && attempt.expired && destination.equals(attempt.target))) {
              synchronized (session) {
                session.serverId = destination;
                heartbeat(session); // Late arrival is still an observed physical effect.
              }
              if (attempt != null && destination.equals(attempt.target)) {
                try {
                  joinRoute(session, attempt.job, "complete");
                } catch (Exception ignored) {
                  /* Poll reconciles with its current lease. */
                }
              }
              release(session);
              recoverLobby(session);
              return;
            }
            synchronized (session) {
              session.serverId = id(event.getServer());
              session.departure = null;
              try {
                heartbeat(session);
              } catch (Exception e) {
                if (refusedByCore(e)) throw e;
                // The arrival is real; heartbeatAll repeats it and ends a long loss of contact.
                log.warn("Arrival awaits retry: {}", e.getMessage());
              }
            }
            io.execute(() -> orient(session, destination));
            String forced = session.hostTarget;
            if (forced != null && destination.equals(lobby)) {
              session.hostTarget = null; // Only the first arrival follows the typed address.
              io.execute(() -> hostRoute(session, forced));
            }
          } catch (Exception e) {
            event.getPlayer().disconnect(screen(event.getPlayer(), message(e)));
          }
        });
  }

  @Subscribe
  public EventTask disconnected(DisconnectEvent event) {
    Session session = session(event.getPlayer());
    if (session == null) return null;
    sessions.remove(event.getPlayer().getUniqueId(), session);
    return EventTask.async(
        () -> {
          try {
            core.post("/internal/v1/game/disconnect", session.body(null));
          } catch (Exception e) {
            log.warn("Disconnect will expire by session lease: {}", e.getMessage());
          }
        });
  }

  /** Tab list header and footer: where the player is, and how to go somewhere else. */
  private void orient(Session session, UUID where) {
    String language = currentLanguage(session.player);
    if (session(session.player) != session || !where.equals(session.serverId)) return;
    String place = where.equals(lobby) ? Messages.text(language, "text.lobby") : worldName(where);
    session.player.sendPlayerListHeaderAndFooter(
        Notices.tabHeader(), Notices.tabFooter(language, place));
  }

  /** The Discord link ended while the player was inside a server of the Society. */
  private static final String SOCIETY_ONLY = "text.only_for_the_society_link_discord_first";

  private void heartbeatAll() {
    for (Session session : sessions.values())
      if (session.heartbeat.compareAndSet(false, true))
        io.execute(
            () -> {
              try {
                synchronized (session) {
                  heartbeat(session);
                }
                confirmArrivals(session);
                JoinAttempt attempt = session.join;
                if (attempt != null
                    && attempt.expired
                    && attempt.connection != null
                    && attempt.connection.isDone()
                    && working.add(CoreClient.uuid(attempt.job, "id"))) {
                  try {
                    processJoin(attempt.job);
                  } catch (Exception ignored) {
                    /* A rotated lease is retried by poll(). */
                  } finally {
                    working.remove(CoreClient.uuid(attempt.job, "id"));
                  }
                }
              } catch (Exception e) {
                if (refusedByCore(e)
                    || System.nanoTime() - session.lastGood > TimeUnit.SECONDS.toNanos(30))
                  session.player.disconnect(
                      e instanceof CoreClient.CoreFailure f
                              && f.systemMessage.id().equals(SOCIETY_ONLY)
                          ? screen(session.player, f.systemMessage)
                          : screen(
                              session.player,
                              "text.your_identity_could_not_be_refreshed_reconnect_after_saving"));
              } finally {
                session.heartbeat.set(false);
              }
            });
  }

  /** Core answered that this session may not go on, unlike Core being out of reach. */
  private static boolean refusedByCore(Exception e) {
    return e instanceof CoreClient.CoreFailure f && (f.status == 403 || f.status == 409);
  }

  private void heartbeat(Session session) throws Exception {
    JsonObject response = core.post("/internal/v1/game/heartbeat", session.body(session.serverId));
    if (response.has("join_results"))
      for (JsonElement value : response.getAsJsonArray("join_results")) {
        JsonObject job = value.getAsJsonObject();
        notice(
            session,
            job,
            "failed",
            "text.travel_to_0_failed_1",
            CoreClient.string(job.getAsJsonObject("payload"), "server_name", "server"),
            reason(job.get("error"), "text.choose_the_destination_again"));
      }
    session.lastGood = System.nanoTime();
  }

  private Session session(Player player) {
    Session s = sessions.get(player.getUniqueId());
    return s != null && s.player == player ? s : null;
  }

  private Session account(UUID account) {
    return sessions.values().stream()
        .filter(s -> CoreClient.uuid(s.data, "account_id").equals(account))
        .findFirst()
        .orElse(null);
  }

  /** /hub: back to the lobby. In the lobby it stops a pending move, or says where you are. */
  private void hub(Player player) {
    Session s = session(player);
    if (s != null && lobby.equals(s.serverId)) {
      // The action bar is a projection, not the authoritative pending request.
      cancelJoin(player, true);
      return;
    }
    submitJoin(player, lobby);
  }

  private static boolean bedrock(Session s) {
    return s == null || CoreClient.string(s.data, "client", "java").equals("bedrock");
  }

  private void submitJoin(Player player, UUID target) {
    io.execute(
        () -> {
          currentLanguage(player);
          try {
            Session s = session(player);
            if (s == null) {
              tellId(player, Tone.WARN, "game.session.pending");
              return;
            }
            JsonObject result =
                core.command(
                    s.data,
                    CoreClient.object("type", "server_join", "id", target),
                    UUID.randomUUID());
            if (session(player) == s) {
              String name = CoreClient.string(result.getAsJsonObject("result"), "server_name", "");
              tell(
                  player,
                  Tone.WAIT,
                  Messages.text(
                      language(player),
                      "text.travel_to_0_is_queued_stay_connected_progress_will_appe_d7984d2d4f",
                      name.isEmpty() ? worldName(s, target) : name));
            }
          } catch (Exception e) {
            tell(player, message(e));
          }
        });
  }

  private String worldName(Session s, UUID id) {
    for (Directory.Entry w : s.worlds)
      if (id.toString().equals(w.id())) return DirectoryText.name(language(s.player), w);
    return Messages.text(language(s.player), "text.lobby");
  }

  /** The player's Minecraft version when the proxy knows it (Java), else null. */
  private static String clientVersion(Player player) {
    try {
      return player.getProtocolVersion().getMostRecentSupportedVersion();
    } catch (RuntimeException e) {
      return null;
    }
  }

  /** The worlds this player may see, cached briefly so tab completion stays quick. */
  private List<Directory.Entry> worlds(Session s, boolean fresh) throws Exception {
    if (!fresh && System.nanoTime() - s.worldsAt < TimeUnit.SECONDS.toNanos(10)) return s.worlds;
    JsonObject request = s.body(null);
    request.remove("server_id");
    request.addProperty("view", "play");
    request.add("query", new JsonObject());
    JsonObject view = core.post("/internal/v1/game/view", request);
    String client = CoreClient.string(s.data, "client", "java");
    String version = clientVersion(s.player);
    String here = s.serverId == null ? null : s.serverId.toString();
    List<Directory.Entry> out = new ArrayList<>();
    for (JsonElement element : view.getAsJsonArray("servers")) {
      JsonObject server = element.getAsJsonObject();
      if (CoreClient.string(server, "kind", "").equals("lobby")) continue;
      out.add(Directory.parse(server, client, version, here));
    }
    s.worlds = List.copyOf(out);
    s.worldsAt = System.nanoTime();
    return s.worlds;
  }

  private static final Set<String> DIRECTORY_COMMANDS = Set.of("worlds", "servers", "play", "guide");

  /**
   * Java players on a backend get the in-game directory menu and the guide's book: the proxy hands
   * these commands to the Paper adapter. Bedrock players and everyone else get the chat form below.
   */
  @Subscribe
  public void command(CommandExecuteEvent event) {
    if (!(event.getCommandSource() instanceof Player player)) return;
    String name = event.getCommand().split(" ", 2)[0].toLowerCase(Locale.ROOT);
    if (!DIRECTORY_COMMANDS.contains(name) || player.getCurrentServer().isEmpty()) return;
    Session s = session(player);
    if (s == null || CoreClient.string(s.data, "client", "java").equals("bedrock")) return;
    if (adapterHere(player))
      event.setResult(CommandExecuteEvent.CommandResult.forwardToServer());
  }

  /** Whether the world this player is in runs the lkjmc Paper adapter. */
  private boolean adapterHere(Player player) {
    try {
      return player
          .getCurrentServer()
          .map(c -> JoinPolicy.adapterEnabled(servers.get(id(c.getServer()))))
          .orElse(false);
    } catch (IllegalArgumentException e) {
      return false;
    }
  }

  private void registerCommands() {
    CommandManager commands = proxy.getCommandManager();
    commands.register(
        commands.metaBuilder("hub").aliases("lobby").plugin(this).build(),
        (SimpleCommand)
            invocation -> {
              if (invocation.source() instanceof Player player) hub(player);
            });
    commands.register(
        commands.metaBuilder("worlds").aliases("servers", "play").plugin(this).build(),
        (SimpleCommand)
            invocation -> {
              if (invocation.source() instanceof Player player)
                io.execute(() -> directory(player, null));
            });
    commands.register(
        commands.metaBuilder("guide").plugin(this).build(),
        (SimpleCommand)
            invocation -> {
              if (invocation.source() instanceof Player player)
                io.execute(
                    () -> {
                      currentLanguage(player);
                      for (Component line : Chat.guide(Guide.pages(language(player), adapterHere(player))))
                        player.sendMessage(line);
                    });
            });
    commands.register(
        commands.metaBuilder("go").aliases("join").plugin(this).build(),
        new SimpleCommand() {
          @Override
          public void execute(Invocation invocation) {
            if (invocation.source() instanceof Player player) go(player, invocation.arguments());
          }

          @Override
          public CompletableFuture<List<String>> suggestAsync(Invocation invocation) {
            return suggestWorlds(invocation, true, false);
          }
        });
    commands.register(
        commands.metaBuilder("connect").plugin(this).build(),
        new SimpleCommand() {
          @Override
          public void execute(Invocation invocation) {
            if (invocation.source() instanceof Player player)
              connect(player, invocation.arguments());
          }

          @Override
          public CompletableFuture<List<String>> suggestAsync(Invocation invocation) {
            return suggestWorlds(invocation, false, true);
          }
        });
  }

  /** Tab completion from the worlds this player may see; never from the full server registry. */
  private CompletableFuture<List<String>> suggestWorlds(
      SimpleCommand.Invocation invocation, boolean withCancel, boolean moddedOnly) {
    if (!(invocation.source() instanceof Player player))
      return CompletableFuture.completedFuture(List.of());
    return CompletableFuture.supplyAsync(
        () -> {
          String[] args = invocation.arguments();
          List<String> out = new ArrayList<>();
          if (withCancel
              && args.length <= 1
              && "cancel".startsWith(args.length == 0 ? "" : args[0].toLowerCase(Locale.ROOT)))
            out.add("cancel");
          Session s = session(player);
          if (s != null)
            try {
              List<Directory.Entry> all = worlds(s, false);
              if (moddedOnly) all = all.stream().filter(Directory.Entry::modded).toList();
              // Closed worlds stay: naming one is how a player learns why it is closed.
              else all = all.stream().filter(Directory.Entry::listed).toList();
              out.addAll(Choices.complete(args, Directory.choices(all), 20));
            } catch (Exception ignored) {
              // Completion is a convenience; the command itself reports real errors.
            }
          return out;
        },
        io);
  }

  private void go(Player player, String[] args) {
    String query = String.join(" ", args).strip();
    if (query.isEmpty()) {
      io.execute(() -> directory(player, null));
      return;
    }
    if (query.equalsIgnoreCase("cancel")) {
      cancelJoin(player);
      return;
    }
    io.execute(
        () -> {
          currentLanguage(player);
          try {
            Session s = session(player);
            if (s == null) {
              tellId(player, Tone.WARN, "game.session.pending");
              return;
            }
            List<Directory.Entry> all = worlds(s, true);
            Choices.Match match = Directory.find(query, all);
            switch (match.kind()) {
              case NONE -> tellId(player, Tone.WARN, "game.go.unknown", query);
              case AMBIGUOUS ->
                  tellId(
                      player,
                      Tone.WARN,
                      "game.go.ambiguous",
                      query,
                      String.join(
                          ", ", match.choices().stream().map(Choices.Choice::name).toList()));
              case FOUND -> {
                Directory.Entry world =
                    all.stream()
                        .filter(w -> w.id().equals(match.found().id()))
                        .findFirst()
                        .orElseThrow();
                enter(player, s, world);
              }
            }
          } catch (Exception e) {
            tell(player, message(e));
          }
        });
  }

  /** One decision for "the player picked this world", shared by /go, clicks, forms and hosts. */
  private void enter(Player player, Session s, Directory.Entry world) {
    if (world.joinable()) {
      submitJoin(player, UUID.fromString(world.id()));
      return;
    }
    if (world.state().equals("modded") && !bedrock(s)) {
      sendCard(player, world);
      return;
    }
    tell(
        player,
        world.state().equals("here") ? Tone.INFO : Tone.WARN,
        DirectoryText.blocked(language(player), world, bedrock(s), clientVersion(player)));
  }

  /** The player typed a world's own address: after the lobby login, take them there. */
  private void hostRoute(Session s, String target) {
    currentLanguage(s.player);
    try {
      List<Directory.Entry> all = worlds(s, true);
      Directory.Entry world =
          all.stream()
              .filter(w -> w.id().equals(target) || w.name().equalsIgnoreCase(target))
              .findFirst()
              .orElse(null);
      if (world == null || session(s.player) != s) return;
      tellId(s.player, Tone.INFO, "game.hosts.greet", s.typedHost, world.name());
      enter(s.player, s, world);
    } catch (Exception e) {
      tell(s.player, message(e));
    }
  }

  /** How to get into a modded world. Java only: Bedrock is told it cannot join instead. */
  private void sendCard(Player player, Directory.Entry world) {
    Session s = session(player);
    boolean canTransfer =
        s != null
            && lobby.equals(s.serverId)
            && player
                .getProtocolVersion()
                .noLessThan(com.velocitypowered.api.network.ProtocolVersion.MINECRAFT_1_20_5);
    for (Component line : Chat.card(ModdedCard.lines(language(player), world, canTransfer)))
      player.sendMessage(line);
  }

  /**
   * Hands a player to a modded world's own address with the 1.20.5 transfer packet. Only from the
   * lobby: leaving a world must go through the normal save-and-depart path first.
   */
  private void connect(Player player, String[] args) {
    String query = String.join(" ", args).strip();
    io.execute(
        () -> {
          currentLanguage(player);
          if (query.isEmpty()) {
            tellId(player, Tone.INFO, "game.connect.usage");
            return;
          }
          try {
            Session s = session(player);
            if (s == null) {
              tellId(player, Tone.WARN, "game.session.pending");
              return;
            }
            List<Directory.Entry> all = worlds(s, true);
            Choices.Match match = Directory.find(query, all);
            if (match.kind() == Choices.Match.Kind.NONE) {
              tellId(player, Tone.WARN, "game.go.unknown", query);
              return;
            }
            if (match.kind() == Choices.Match.Kind.AMBIGUOUS) {
              tellId(
                  player,
                  Tone.WARN,
                  "game.go.ambiguous",
                  query,
                  String.join(", ", match.choices().stream().map(Choices.Choice::name).toList()));
              return;
            }
            Directory.Entry world =
                all.stream()
                    .filter(w -> w.id().equals(match.found().id()))
                    .findFirst()
                    .orElseThrow();
            if (!world.modded()) {
              tellId(player, Tone.INFO, "game.connect.not_modded", world.name());
              return;
            }
            if (bedrock(s)) {
              tellId(player, Tone.WARN, "game.modded.bedrock", world.name());
              return;
            }
            if (!JoinPolicy.directTransfer(CoreClient.string(s.data, "client", "java"), world)) {
              sendCard(player, world);
              return;
            }
            if (s.serverId == null || !s.serverId.equals(lobby)) {
              tellId(player, Tone.WARN, "game.modded.lobby_only");
              return;
            }
            if (!player
                .getProtocolVersion()
                .noLessThan(com.velocitypowered.api.network.ProtocolVersion.MINECRAFT_1_20_5)) {
              tellId(player, Tone.WARN, "game.modded.transfer_old");
              sendCard(player, world);
              return;
            }
            tellId(player, Tone.WAIT, "game.modded.transferring", world.name());
            int split = world.directAddress().lastIndexOf(':');
            String host =
                split < 0 ? world.directAddress() : world.directAddress().substring(0, split);
            int port =
                split < 0 ? 25565 : Integer.parseInt(world.directAddress().substring(split + 1));
            player.transferToHost(InetSocketAddress.createUnresolved(host, port));
          } catch (Exception e) {
            tell(player, message(e));
          }
        });
  }

  /**
   * The server directory outside a chest menu. Bedrock players get a button form (no hover, no chat
   * clicks); everyone else, and Bedrock when the form cannot be sent, gets a chat list that can be
   * used by typing alone.
   *
   * @param district a lobby district (survival, creative, modded), or null for every world
   */
  private void directory(Player player, String district) {
    currentLanguage(player);
    try {
      Session s = session(player);
      if (s == null) {
        tellId(player, Tone.WARN, "game.session.pending");
        return;
      }
      List<Directory.Entry> all = worlds(s, true);
      Directory.Shown shown = Directory.shown(all, district, bedrock(s));
      if (session(player) != s) return;
      String language = language(player);
      if (bedrock(s) && form(player, s, district, DirectoryForm.list(language, district, shown), all))
        return;
      for (Component line : Notices.worldList(language, district, shown, !bedrock(s)))
        player.sendMessage(line);
    } catch (Exception e) {
      tell(player, message(e));
    }
  }

  /** Sends one form; a press on a world enters it or opens the form that says why not. */
  private boolean form(
      Player player,
      Session s,
      String district,
      DirectoryForm.Form form,
      List<Directory.Entry> all) {
    if (!proxy.getPluginManager().isLoaded("floodgate")) return false;
    return BedrockForms.send(
        FloodgateApi.getInstance(),
        player.getUniqueId(),
        form,
        index ->
            io.execute(
                () -> {
                  if (session(player) != s || index < 0 || index >= form.buttons().size()) return;
                  currentLanguage(player);
                  DirectoryForm.Button button = form.buttons().get(index);
                  Directory.Entry world =
                      all.stream().filter(w -> w.id().equals(button.id())).findFirst().orElse(null);
                  switch (button.kind()) {
                    case JOIN -> {
                      if (world != null) enter(player, s, world);
                    }
                    case DETAIL -> {
                      if (world == null) return;
                      DirectoryForm.Form detail =
                          DirectoryForm.detail(language(player), world, clientVersion(player));
                      // If the second form cannot be shown, the same words go to chat.
                      if (!form(player, s, district, detail, all)) enter(player, s, world);
                    }
                    case BACK -> directory(player, district);
                    case CLOSE -> {}
                  }
                }),
        () -> {});
  }

  private void cancelJoin(Player player) {
    cancelJoin(player, false);
  }

  private void cancelJoin(Player player, boolean alreadyInLobby) {
    io.execute(
        () -> {
          Session s = session(player);
          if (s == null) return;
          currentLanguage(player);
          try {
            JsonObject body = s.body(null);
            body.addProperty("join_phase", "cancel");
            JsonObject result = core.post("/internal/v1/game/route", body);
            s.bar = null;
            if (alreadyInLobby && session(player) == s && lobby.equals(s.serverId)) {
              var current = player.getCurrentServer().orElseThrow();
              current.sendPluginMessage(
                  channel,
                  bridge.encode(
                      CoreClient.object(
                          "op",
                          "lobby-arrival",
                          "nonce",
                          UUID.randomUUID(),
                          "native_uuid",
                          player.getUniqueId(),
                          "session_id",
                          s.data.get("session_id").getAsString(),
                          "expires_at",
                          System.currentTimeMillis() + 15_000)));
            }
            if (session(player) == s)
              tellId(
                  player,
                  Tone.INFO,
                  result.get("cancelled").getAsInt() > 0
                      ? "text.travel_cancelled_choose_a_server_when_you_are_ready"
                      : alreadyInLobby
                          ? "game.hub.already"
                          : "text.there_is_no_waiting_travel_request_to_cancel");
          } catch (Exception e) {
            if (session(player) == s) tellId(player, Tone.WARN, "game.cancel.failed");
          }
        });
  }

  private void poll() {
    if (!ready || working.size() >= 16) return;
    try {
      JsonElement value = core.post("/internal/v1/poll", new JsonObject()).get("job");
      if (value.isJsonNull()) return;
      JsonObject job = value.getAsJsonObject();
      UUID id = CoreClient.uuid(job, "id");
      if (!working.add(id)) return;
      io.execute(
          () -> {
            try {
              if (job.get("kind").getAsString().equals("player.join")) processJoin(job);
              else {
                Optional<JsonObject> receipt = receipts.read(id);
                JsonObject result;
                if (receipt.isPresent()) result = receipt.get().getAsJsonObject("result");
                else if (job.get("kind").getAsString().equals("player.kick")) {
                  JsonObject payload = job.getAsJsonObject("payload");
                  Session s = account(CoreClient.uuid(payload, "account_id"));
                  if (s != null)
                    s.player.disconnect(
                        Notices.kicked(
                            currentLanguage(s.player),
                            payload.has("reason") && !payload.get("reason").isJsonNull()
                                ? payload.get("reason").getAsString()
                                : null));
                  result = CoreClient.object("effect", "committed");
                } else
                  throw new IllegalArgumentException(
                      com.lkjsxc.lkjmc.common.SystemMessage.of(
                              "text.this_connection_action_is_not_supported")
                          .toString());
                receipts.write(
                    id, CoreClient.object("id", id, "phase", "committed", "result", result));
                core.ack(job, "succeeded", result, null, null);
              }
            } catch (Exception e) {
              log.warn("Connection result awaits retry: {}", e.getMessage());
              if (job.get("kind").getAsString().equals("player.join")) {
                Session s = account(CoreClient.uuid(job, "actor"));
                JsonObject payload = job.getAsJsonObject("payload");
                if (s != null
                    && payload.has("session_id")
                    && CoreClient.uuid(s.data, "session_id")
                        .equals(CoreClient.uuid(payload, "session_id")))
                  notice(
                      s,
                      job,
                      "contact",
                      "text.travel_to_0_could_not_be_confirmed_by_the_connection_se_0699246d84",
                      CoreClient.string(
                          payload, "server_name", job.get("server_id").getAsString()));
              }
            } finally {
              working.remove(id);
            }
          });
    } catch (Exception e) {
      log.warn("Connection poll awaits retry: {}", e.getMessage());
    }
  }

  private JsonObject joinBody(JsonObject job, String phase) {
    JsonObject payload = job.getAsJsonObject("payload");
    JsonObject body =
        CoreClient.object(
            "account_id",
            job.get("actor"),
            "session_id",
            payload.get("session_id"),
            "server_id",
            job.get("server_id"),
            "join_job_id",
            job.get("id"),
            "lease_token",
            job.get("lease_token"),
            "join_phase",
            phase);
    return body;
  }

  private JsonObject joinRoute(Session s, JsonObject job, String phase) throws Exception {
    if (session(s.player) != s
        || !CoreClient.uuid(s.data, "session_id")
            .equals(CoreClient.uuid(job.getAsJsonObject("payload"), "session_id")))
      throw new IllegalArgumentException(
          com.lkjsxc.lkjmc.common.SystemMessage.of(
                  "text.your_game_session_has_changed_choose_the_destination_again")
              .toString());
    return core.post("/internal/v1/game/route", joinBody(job, phase));
  }

  private void notice(Session s, JsonObject job, String phase, String key, Object... values) {
    if (session(s.player) != s || !s.player.isActive()) return;
    UUID id = CoreClient.uuid(job, "id");
    long now = System.nanoTime();
    Tone tone =
        switch (phase) {
          case "succeeded" -> Tone.SUCCESS;
          case "failed", "fencing", "contact" -> Tone.ERROR;
          case "cancelled", "replaced" -> Tone.INFO;
          default -> Tone.WAIT;
        };
    long since = s.started.computeIfAbsent(id, t -> now);
    String name = values.length > 0 ? String.valueOf(values[0]) : "";
    switch (phase) {
      case "waking" -> s.bar = new BarState("game.bar.waking", name, since);
      case "preparing", "registering" -> s.bar = new BarState("game.bar.preparing", name, since);
      case "connecting" -> s.bar = new BarState("game.bar.moving", name, since);
      default -> {
        s.bar = null;
        if (!phase.equals("confirming")) s.started.remove(id);
      }
    }
    synchronized (s.notices) {
      // A step is said once per move, and a move gets one waiting line: polling must not repeat
      // it, and the steps between are on the line above the hotbar.
      Notice old = s.notices.get(id);
      if (old != null && old.phase.equals(phase)) return;
      boolean waited = old != null && old.waited;
      boolean say = Notices.inChat(phase, waited);
      if (s.notices.size() >= 64 && !s.notices.containsKey(id))
        s.notices.remove(s.notices.keySet().iterator().next());
      s.notices.put(id, new Notice(phase, waited || say && tone == Tone.WAIT));
      if (!say) return;
    }
    // Returning to the lobby is greeted by the lobby itself; a second welcome is only noise.
    if (key.equals("text.arrived_at_0") && lobby.equals(CoreClient.uuid(job, "server_id"))) return;
    String language = currentLanguage(s.player);
    Object[] worded =
        Arrays.stream(values).map(v -> v instanceof Wording w ? w.in(language) : v).toArray();
    tell(s.player, tone, Messages.render(language, SystemMessage.of(key, worded)));
    if (key.equals("text.arrived_at_0")) s.player.showTitle(Notices.arrived(language, name));
  }

  /**
   * Repaints the waiting line every two seconds so the player always sees live progress: what is
   * happening, how long it has taken, how long it usually takes and how to stop. Past the usual
   * time the line says so, and one chat line offers the choice to keep waiting or stop. Core ends a
   * start-up that takes ten minutes and that failure arrives as its own message.
   */
  private void paintBars() {
    for (Session s : sessions.values()) {
      BarState bar = s.bar;
      if (bar == null) continue;
      long seconds = TimeUnit.NANOSECONDS.toSeconds(System.nanoTime() - bar.since());
      if (seconds > 660) {
        s.bar = null;
        continue;
      }
      String language = language(s.player);
      String id = Notices.barId(bar.id(), seconds);
      if (id.equals("game.bar.slow") && s.slowTold != bar.since()) {
        s.slowTold = bar.since();
        tellId(s.player, Tone.WARN, "game.wait.slow", bar.name());
      }
      s.player.sendActionBar(Notices.bar(language, bar.id(), bar.name(), seconds));
    }
  }

  private void processJoin(JsonObject job) throws Exception {
    JsonObject payload = job.getAsJsonObject("payload");
    Session s = account(CoreClient.uuid(job, "actor"));
    // Old, unbound jobs are deliberately rejected. Never adopt a reconnected player.
    if (!payload.has("session_id")) {
      core.ack(
          job,
          "failed",
          CoreClient.object("effect", "none"),
          null,
          SystemMessage.of(
                  "text.this_old_travel_request_has_no_game_session_choose_a_de_56a8edef95")
              .toString());
      return;
    }
    if (s == null
        || !CoreClient.uuid(s.data, "session_id").equals(CoreClient.uuid(payload, "session_id"))) {
      // This proxy no longer owns the original Player connection; it cannot
      // perform that session's old connect, even if its Core lease remains.
      JsonObject body = joinBody(job, "fence");
      body.addProperty(
          "error",
          SystemMessage.of("text.the_original_game_session_ended_choose_the_destination_09601aa294")
              .toString());
      core.post("/internal/v1/game/route", body);
      return;
    }
    UUID target = CoreClient.uuid(job, "server_id");
    String targetName = CoreClient.string(payload, "server_name", target.toString());
    JoinAttempt attempt = null;
    try {
      JoinAttempt previousAttempt = s.join;
      if (previousAttempt != null && previousAttempt.expired) {
        if (previousAttempt.connection != null && !previousAttempt.connection.isDone()) {
          // A timeout is not a fence. Keep the effect boundary until Velocity's
          // bounded connection/read timeout has actually ended the network attempt.
          core.ack(job, "leased", null, CoreClient.object("phase", "connecting"), null);
          return;
        }
        if (CoreClient.uuid(previousAttempt.job, "id").equals(CoreClient.uuid(job, "id"))) {
          synchronized (s) {
            s.serverId = s.player.getCurrentServer().map(c -> id(c.getServer())).orElse(null);
            heartbeat(s);
          }
          JsonObject fenced = joinRoute(s, job, "fence");
          s.join = null;
          release(s);
          String state = CoreClient.string(fenced, "state", "failed");
          if (state.equals("succeeded")) arrived(s, job, targetName);
          else
            notice(
                s,
                job,
                state,
                "text.travel_to_0_failed_1",
                targetName,
                reason(
                    null,
                    "text.the_destination_did_not_confirm_in_time_choose_a_server_b3bf605290"));
          return;
        }
      }
      synchronized (s.confirmations) {
        if (s.confirmations.size() >= 32
            && !s.confirmations.containsKey(CoreClient.uuid(job, "id")))
          throw new IllegalArgumentException(
              SystemMessage.of(
                      "text.your_arrival_is_still_being_confirmed_wait_before_choos_f9bcbb55a1")
                  .toString());
      }
      // Recover a real arrival before consulting startup freshness. A lost response
      // must never turn an already observed destination into a waiting startup job.
      if (s.player.getCurrentServer().isPresent()
          && id(s.player.getCurrentServer().get().getServer()).equals(target)
          && (s.join == null || !s.join.expired)) {
        attempt = new JoinAttempt(job, target);
        s.confirmations.put(CoreClient.uuid(job, "id"), job);
        synchronized (s) {
          s.serverId = target;
          heartbeat(s);
        }
        JsonObject completed = joinRoute(s, job, "complete");
        if (CoreClient.string(completed, "state", "").equals("succeeded")) {
          notice(s, job, "succeeded", "text.arrived_at_0", targetName);
          s.confirmations.remove(CoreClient.uuid(job, "id"));
          if (s.join != null
              && CoreClient.uuid(s.join.job, "id").equals(CoreClient.uuid(job, "id")))
            s.join = null;
        }
        s.confirmations.remove(CoreClient.uuid(job, "id"));
        return;
      }
      JsonObject route = joinRoute(s, job, "check");
      String state = CoreClient.string(route, "state", "");
      if (!state.equals("leased")) {
        if (s.join != null && CoreClient.uuid(s.join.job, "id").equals(CoreClient.uuid(job, "id")))
          s.join = null;
        if (state.equals("succeeded")
            && s.player.getCurrentServer().isPresent()
            && id(s.player.getCurrentServer().get().getServer()).equals(target))
          notice(s, job, state, "text.arrived_at_0", targetName);
        if (state.equals("failed"))
          notice(
              s,
              job,
              state,
              "text.travel_to_0_failed_1",
              targetName,
              reason(route.get("error"), "text.choose_the_destination_again"));
        if (state.equals("cancelled"))
          notice(
              s,
              job,
              state,
              "text.travel_to_0_was_cancelled_choose_a_server_when_you_are_ready",
              targetName);
        return;
      }
      if (payload.has("superseded") && s.replacements.put(CoreClient.uuid(job, "id"), true) == null)
        for (JsonElement old : payload.getAsJsonArray("superseded"))
          if (!old.isJsonNull())
            notice(
                s,
                job,
                "replaced",
                "text.travel_to_0_was_cancelled_because_another_destination_was_chosen",
                old.getAsString());
      if (!route.get("ready").getAsBoolean()) {
        JsonObject startup =
            route.has("startup") && !route.get("startup").isJsonNull()
                ? route.getAsJsonObject("startup")
                : new JsonObject();
        String observed = CoreClient.string(route, "observed", "stopped");
        String phase =
            observed.equals("starting") || CoreClient.string(startup, "state", "").equals("leased")
                ? "preparing"
                : "waking";
        if (CoreClient.string(startup, "state", "").equals("failed"))
          throw new IllegalArgumentException(
              com.lkjsxc.lkjmc.common.SystemMessage.of(
                      "text.server_startup_failed_check_the_server_status_or_ask_it_39329d57e3")
                  .toString());
        notice(
            s,
            job,
            phase,
            phase.equals("waking")
                ? "text.waking_0_stay_connected_cancel_with_go_cancel"
                : "text.preparing_0_waiting_for_verified_readiness_cancel_with_go_cancel",
            targetName);
        core.ack(
            job,
            "waiting",
            null,
            CoreClient.object("phase", phase, "server_name", targetName),
            null);
        return;
      }
      if (session(s.player) != s)
        throw new IllegalArgumentException(
            com.lkjsxc.lkjmc.common.SystemMessage.of(
                    "text.your_game_session_has_changed_choose_the_destination_again")
                .toString());
      RegisteredServer backend =
          proxy
              .getServer(name(target))
              .orElseThrow(() -> new Waiting("Registering the destination."));
      synchronized (s) {
        if (s.join != null
            && !s.join.expired
            && !CoreClient.uuid(s.join.job, "id").equals(CoreClient.uuid(job, "id")))
          throw new Waiting("Waiting for the previous connection to finish.");
        route = joinRoute(s, job, "connect");
        if (!CoreClient.string(route, "state", "").equals("leased")) return;
        attempt = new JoinAttempt(job, target);
        s.abandoned.remove(target); // A new explicit request can intentionally choose it again.
        s.join = attempt;
      }
      notice(s, job, "connecting", "text.0_is_ready_saving_and_connecting_now", targetName);
      if (s.player.getCurrentServer().isEmpty()
          || !id(s.player.getCurrentServer().get().getServer()).equals(target)) {
        CompletableFuture<ConnectionRequestBuilder.Result> connection =
            s.player.createConnectionRequest(backend).connect();
        attempt.connection = connection;
        try {
          ConnectionRequestBuilder.Result result = connection.get(20, TimeUnit.SECONDS);
          if (!result.isSuccessful()) {
            SystemMessage why = attempt.rejection;
            if (why == null
                && result.getStatus() == ConnectionRequestBuilder.Status.SERVER_DISCONNECTED) {
              // The world itself said no (whitelist, ban, full). Its words come first.
              Component reason = Chat.quoted(result.getReasonComponent().orElse(null));
              if (reason != null && !attempt.reasonShown.getAndSet(true) && session(s.player) == s)
                s.player.sendMessage(Notices.refused(language(s.player), targetName, reason));
              why = SystemMessage.of("game.join.refused_next");
            }
            if (why == null)
              why =
                  SystemMessage.of(
                      "text.the_transfer_failed_check_access_pvp_cooldown_and_server_status");
            throw new IllegalArgumentException(why.toString());
          }
        } catch (TimeoutException e) {
          attempt.expired = true;
          s.abandoned.put(target, System.nanoTime() + TimeUnit.SECONDS.toNanos(60));
          // Do not cancel the future: cancellation only hides completion and
          // cannot prove the underlying backend connection has stopped.
          throw new IllegalArgumentException(
              com.lkjsxc.lkjmc.common.SystemMessage.of(
                      "text.the_destination_did_not_confirm_in_time_you_can_stay_he_9eef463819")
                  .toString());
        }
      }
      // The connection future and the event can complete in either order. Persist our
      // own observation before settling, instead of declaring success on acceptance.
      if (session(s.player) != s
          || s.player.getCurrentServer().isEmpty()
          || !id(s.player.getCurrentServer().get().getServer()).equals(target))
        throw new IllegalArgumentException(
            com.lkjsxc.lkjmc.common.SystemMessage.of(
                    "text.the_destination_was_not_observed_stay_here_and_choose_a_d55df68f19")
                .toString());
      s.confirmations.put(CoreClient.uuid(job, "id"), job);
      synchronized (s) {
        s.serverId = target;
        heartbeat(s);
      }
      route = joinRoute(s, job, "complete");
      if (CoreClient.string(route, "state", "").equals("succeeded"))
        notice(s, job, "succeeded", "text.arrived_at_0", targetName);
      s.confirmations.remove(CoreClient.uuid(job, "id"));
      s.join = null;
    } catch (Waiting e) {
      notice(
          s,
          job,
          "registering",
          "text.0_is_preparing_its_connection_stay_connected_cancel_wit_cccad8cd63",
          targetName);
      core.ack(
          job,
          "waiting",
          null,
          CoreClient.object("phase", "registering", "server_name", targetName),
          null);
    } catch (Exception e) {
      // Arrival is an effect even if Core was temporarily unreachable. Keep this
      // job recoverable and retry its observation instead of claiming effect:none.
      if (session(s.player) == s
          && s.player.getCurrentServer().isPresent()
          && id(s.player.getCurrentServer().get().getServer()).equals(target)
          && !(e instanceof TimeoutException)
          && attempt != null
          && !attempt.expired) {
        s.join = null; // Physical connection finished; Core still fences an uncommitted job.
        notice(
            s,
            job,
            "confirming",
            "text.connected_to_0_confirming_the_arrival_record_stay_connected",
            targetName);
        throw e;
      }
      s.confirmations.remove(CoreClient.uuid(job, "id"));
      if (attempt != null) attempt.expired = true;
      release(s);
      String error = message(e);
      // A lost API response may follow a real arrival. Recheck Core's terminal state;
      // never replace an observed success with a failure or replay a connection.
      if (attempt != null && attempt.connection != null && !attempt.connection.isDone()) {
        notice(s, job, "fencing", "text.travel_to_0_failed_1", targetName, error(error));
        // Keep the old attempt until its natural completion; timer retries with
        // the same lease and poll retries after lease rotation both observe it.
        return;
      }
      synchronized (s) {
        s.serverId = s.player.getCurrentServer().map(c -> id(c.getServer())).orElse(null);
        heartbeat(s);
      }
      JsonObject body = joinBody(job, attempt == null ? "fail" : "fence");
      body.addProperty("error", error);
      JsonObject result = core.post("/internal/v1/game/route", body);
      String state = CoreClient.string(result, "state", "failed");
      if (attempt != null) s.join = null;
      if (state.equals("succeeded")) notice(s, job, state, "text.arrived_at_0", targetName);
      else if (state.equals("cancelled"))
        notice(
            s,
            job,
            state,
            "text.travel_to_0_was_cancelled_choose_a_server_when_you_are_ready",
            targetName);
      else notice(s, job, state, "text.travel_to_0_failed_1", targetName, error(error));
      if (attempt != null
          && attempt.expired
          && s.player.getCurrentServer().isPresent()
          && id(s.player.getCurrentServer().get().getServer()).equals(target)
          && !state.equals("succeeded")) recoverLobby(s);
    }
  }

  /** A slow arrival is still a welcome, unless the player has moved on since. */
  private void arrived(Session s, JsonObject job, String targetName) {
    boolean stillHere =
        s.player.getCurrentServer().isPresent()
            && id(s.player.getCurrentServer().get().getServer())
                .equals(CoreClient.uuid(job, "server_id"));
    notice(
        s,
        job,
        "succeeded",
        stillHere ? "text.arrived_at_0" : "text.your_arrival_at_0_was_confirmed",
        targetName);
  }

  private void confirmArrivals(Session s) {
    if (session(s.player) != s) return;
    List<JsonObject> pending;
    synchronized (s.confirmations) {
      pending = List.copyOf(s.confirmations.values());
    }
    for (JsonObject job : pending) {
      try {
        String state = CoreClient.string(joinRoute(s, job, "complete"), "state", "");
        if (Set.of("succeeded", "failed", "cancelled").contains(state)) {
          s.confirmations.remove(CoreClient.uuid(job, "id"), job);
          String targetName =
              CoreClient.string(
                  job.getAsJsonObject("payload"),
                  "server_name",
                  job.get("server_id").getAsString());
          if (state.equals("succeeded")) arrived(s, job, targetName);
        }
      } catch (Exception e) {
        log.warn("Arrival record awaits retry: {}", e.getMessage());
      }
    }
  }

  private void recoverLobby(Session s) {
    if (session(s.player) != s) return;
    proxy
        .getServer(name(lobby))
        .ifPresent(
            backend -> {
              s.recoveryLobby.set(true);
              s.player.createConnectionRequest(backend).connect();
            });
  }

  private void release(Session session) {
    if (session == null) return;
    JsonObject body = session.departure;
    session.departure = null;
    if (body == null) return;
    try {
      body = body.deepCopy();
      body.addProperty("op", "release");
      if (session.player.getCurrentServer().isPresent())
        session.player.getCurrentServer().get().sendPluginMessage(channel, bridge.encode(body));
    } catch (Exception e) {
      log.warn("Departure will expire: {}", e.getMessage());
    }
  }

  private static String name(UUID id) {
    return "lkjmc-" + id;
  }

  private UUID id(RegisteredServer server) {
    String name = server.getServerInfo().getName();
    if (!name.startsWith("lkjmc-"))
      throw new IllegalArgumentException(
          com.lkjsxc.lkjmc.common.SystemMessage.of(
                  "text.this_destination_is_not_registered_with_lkjmc")
              .toString());
    UUID id = UUID.fromString(name.substring(6));
    if (!servers.containsKey(id))
      throw new IllegalArgumentException(
          com.lkjsxc.lkjmc.common.SystemMessage.of(
                  "text.the_destination_registration_was_not_found")
              .toString());
    return id;
  }

  /** The last known language, for places that cannot wait for Core. */
  private String language(Player player) {
    String known = languages.get(player.getUniqueId());
    return known == null ? "en" : known;
  }

  /**
   * Asks Core for the account's language. It can change at any time in a backend's menu or on the
   * Web, and the projection only follows some seconds later, so ask before speaking to a player.
   * Without an answer the last known language stays. Never call this on an event or timer thread.
   */
  private String currentLanguage(Player player) {
    long asked = languages.ask();
    try {
      JsonObject profile =
          core.get("/internal/v1/game/profile/" + player.getUniqueId(), LANGUAGE_WAIT);
      languages.learn(player.getUniqueId(), CoreClient.string(profile, "language", "en"), asked);
    } catch (Exception e) {
      log.debug("Keeping the last known language: {}", e.getMessage());
    }
    return language(player);
  }

  private Component text(Player player, String encoded) {
    return Component.text(Messages.error(language(player), encoded));
  }

  private Component text(Player player, SystemMessage message) {
    return Component.text(Messages.render(language(player), message));
  }

  /** A part of a message that is worded only when the message is said. */
  private interface Wording {
    String in(String language);
  }

  private static Wording reason(JsonElement value, String fallbackId) {
    return language -> {
      if (value == null || value.isJsonNull()) return Messages.text(language, fallbackId);
      return value.isJsonPrimitive()
          ? Messages.error(language, value.getAsString())
          : Messages.render(language, value);
    };
  }

  private static Wording error(String encoded) {
    return language -> Messages.error(language, encoded);
  }

  private Component screen(Player player, String encoded) {
    return screen(player, SystemMessage.decode(encoded));
  }

  /** The player was in and is now out: "You were disconnected", then what to do. */
  private Component screen(Player player, SystemMessage message) {
    return Notices.screen(language(player), "game.screen.title", message);
  }

  /**
   * The player never got in: "Could not connect", then what to do. Before the first successful
   * login the account's language is not known, so the screen is shown in every language.
   */
  private Component refused(Player player, SystemMessage message) {
    return Notices.screen(languages.get(player.getUniqueId()), "game.screen.refused", message);
  }

  private void tell(Player player, String encoded) {
    tell(player, Tone.ERROR, Messages.error(language(player), encoded));
  }

  private void tell(Player player, SystemMessage message) {
    tell(player, Tone.INFO, Messages.render(language(player), message));
  }

  private void tell(Player player, Tone tone, String text) {
    player.sendMessage(Chat.line(tone, text));
  }

  private void tellId(Player player, Tone tone, String id, Object... values) {
    tell(player, tone, Messages.text(language(player), id, values));
  }

  private static String message(Exception error) {
    return error instanceof CoreClient.CoreFailure failure
        ? failure.systemMessage.toString()
        : SystemMessage.decode(error.getMessage()).toString();
  }

  @Subscribe
  public void shutdown(ProxyShutdownEvent event) {
    ready = false;
    timers.shutdownNow();
    io.shutdown();
    if (core != null) core.close();
  }

  private static final class BoundedMap<K, V> extends LinkedHashMap<K, V> {
    private final int limit;

    BoundedMap(int limit) {
      this.limit = limit;
    }

    @Override
    protected boolean removeEldestEntry(Map.Entry<K, V> entry) {
      return size() > limit;
    }
  }

  private static final class Session {
    final Player player;
    final JsonObject data;
    final AtomicBoolean heartbeat = new AtomicBoolean();
    volatile UUID serverId;
    volatile long lastGood = System.nanoTime();
    volatile JsonObject departure;
    final AtomicBoolean recoveryLobby = new AtomicBoolean();
    volatile JoinAttempt join;
    volatile List<Directory.Entry> worlds = List.of();
    volatile long worldsAt = System.nanoTime() - TimeUnit.HOURS.toNanos(1);
    volatile BarState bar;
    volatile long slowTold;
    volatile String typedHost = "";
    volatile String hostTarget;
    volatile UUID initialTarget;
    final Map<UUID, Long> started = new ConcurrentHashMap<>();
    final Map<UUID, Notice> notices = new LinkedHashMap<>();
    final Map<UUID, Boolean> replacements =
        java.util.Collections.synchronizedMap(new BoundedMap<>(32));
    final Map<UUID, Long> abandoned = java.util.Collections.synchronizedMap(new BoundedMap<>(32));
    final Map<UUID, JsonObject> confirmations =
        java.util.Collections.synchronizedMap(new LinkedHashMap<>());

    Session(Player player, JsonObject data) {
      this.player = player;
      this.data = data;
    }

    JsonObject body(UUID target) {
      return CoreClient.object(
          "account_id",
          data.get("account_id").getAsString(),
          "session_id",
          data.get("session_id").getAsString(),
          "server_id",
          target);
    }
  }

  private static final class JoinAttempt {
    final JsonObject job;
    final UUID target;
    volatile boolean expired;
    volatile SystemMessage rejection;
    final AtomicBoolean reasonShown = new AtomicBoolean();
    volatile CompletableFuture<ConnectionRequestBuilder.Result> connection;

    JoinAttempt(JsonObject job, UUID target) {
      this.job = job;
      this.target = target;
    }
  }

  /** The last step said for one move, and whether the move already has its waiting line. */
  private record Notice(String phase, boolean waited) {}

  /** What the action bar shows while the player waits for a world. */
  private record BarState(String id, String name, long since) {}

  private record Departure(Session session, UUID source, CompletableFuture<JsonObject> response) {}

  private static final class Waiting extends Exception {
    Waiting(String message) {
      super(message);
    }
  }
}
