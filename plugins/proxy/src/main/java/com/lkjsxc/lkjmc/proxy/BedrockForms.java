package com.lkjsxc.lkjmc.proxy;

import com.lkjsxc.lkjmc.common.DirectoryForm;
import java.lang.reflect.Method;
import java.util.UUID;
import java.util.function.Consumer;
import java.util.function.IntConsumer;

/**
 * Sends a {@link DirectoryForm} to a Bedrock player through Floodgate.
 *
 * <p>Floodgate ships the form library (Cumulus) inside its own jar. The adapter compiles against
 * Floodgate's identity interfaces only, so the few form calls are made by name here. Their shape
 * was read from the Floodgate jar the proxy runs (SimpleForm.builder, title, content, button,
 * validResultHandler, closedOrInvalidResultHandler, build; FloodgateApi.sendForm(UUID, Form)).
 *
 * <p>Nothing here may break a command: if Floodgate is missing, older, or refuses the form, the
 * caller gets {@code false} and shows the same directory as plain chat lines instead.
 */
final class BedrockForms {
  private BedrockForms() {}

  /**
   * @param api the FloodgateApi instance
   * @param chosen called with the index of the pressed button
   * @param closed called when the player closes the form without choosing
   * @return true when Floodgate accepted the form for this player
   */
  static boolean send(
      Object api, UUID player, DirectoryForm.Form form, IntConsumer chosen, Runnable closed) {
    try {
      ClassLoader loader = api.getClass().getClassLoader();
      Class<?> simple = Class.forName("org.geysermc.cumulus.form.SimpleForm", true, loader);
      Class<?> builderType =
          Class.forName("org.geysermc.cumulus.form.SimpleForm$Builder", true, loader);
      Class<?> base = Class.forName("org.geysermc.cumulus.form.util.FormBuilder", true, loader);
      Class<?> formType = Class.forName("org.geysermc.cumulus.form.Form", true, loader);
      Class<?> response =
          Class.forName("org.geysermc.cumulus.response.SimpleFormResponse", true, loader);
      Method clicked = response.getMethod("clickedButtonId");
      Object builder = simple.getMethod("builder").invoke(null);
      base.getMethod("title", String.class).invoke(builder, form.title());
      builderType.getMethod("content", String.class).invoke(builder, form.content());
      Method button = builderType.getMethod("button", String.class);
      for (DirectoryForm.Button b : form.buttons()) button.invoke(builder, b.label());
      Consumer<Object> valid =
          result -> {
            try {
              chosen.accept((Integer) clicked.invoke(result));
            } catch (ReflectiveOperationException | RuntimeException e) {
              closed.run();
            }
          };
      base.getMethod("validResultHandler", Consumer.class).invoke(builder, valid);
      base.getMethod("closedOrInvalidResultHandler", Runnable.class).invoke(builder, closed);
      Object built = base.getMethod("build").invoke(builder);
      return Boolean.TRUE.equals(
          floodgate(api).getMethod("sendForm", UUID.class, formType).invoke(api, player, built));
    } catch (ReflectiveOperationException | LinkageError | RuntimeException e) {
      return false;
    }
  }

  /** The public interface that declares sendForm; the implementation class may not be public. */
  private static Class<?> floodgate(Object api) throws ClassNotFoundException {
    return Class.forName(
        "org.geysermc.floodgate.api.FloodgateApi", true, api.getClass().getClassLoader());
  }
}
