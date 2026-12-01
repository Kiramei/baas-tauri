package io.github.kiramei.baas_tauri

import android.view.InputEvent
import java.lang.reflect.InvocationTargetException
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class DisplayInputTest {
  private val lookups = mutableListOf<String>()

  @Test fun prefersGlobalWhenBothApisAreAvailable() {
    resolveWith(AvailableInputManager::class.java)
    assertEquals(listOf(GLOBAL), lookups)
  }

  @Test fun usesLegacyWhenGlobalClassIsMissing() {
    resolveWith(null)
    assertEquals(listOf(GLOBAL, LEGACY), lookups)
  }

  @Test fun usesLegacyWhenGlobalMethodsAreMissing() {
    resolveWith(Any::class.java)
    resolveWith(MissingInjectMethod::class.java)
    assertEquals(listOf(GLOBAL, LEGACY, GLOBAL, LEGACY), lookups)
  }

  @Test fun propagatesFailureFromGlobalGetInstance() {
    val error = assertThrows(InvocationTargetException::class.java) {
      resolveWith(UnavailableService::class.java)
    }
    assertEquals("input service unavailable", error.cause?.message)
    assertEquals(listOf(GLOBAL), lookups)
  }

  private fun resolveWith(global: Class<*>?) {
    DisplayInput.resolveInjector { name ->
      lookups.add(name)
      when (name) {
        GLOBAL -> global ?: throw ClassNotFoundException(name)
        LEGACY -> AvailableInputManager::class.java
        else -> error("Unexpected class: $name")
      }
    }
  }

  class AvailableInputManager {
    companion object {
      @JvmStatic fun getInstance() = AvailableInputManager()
    }

    @Suppress("UNUSED_PARAMETER")
    fun injectInputEvent(event: InputEvent, mode: Int) = true
  }

  class MissingInjectMethod {
    companion object {
      @JvmStatic fun getInstance(): MissingInjectMethod = error("Incomplete API should never be initialized")
    }
  }

  class UnavailableService {
    companion object {
      @JvmStatic fun getInstance(): UnavailableService = error("input service unavailable")
    }

    @Suppress("UNUSED_PARAMETER")
    fun injectInputEvent(event: InputEvent, mode: Int) = true
  }

  private companion object {
    const val GLOBAL = "android.hardware.input.InputManagerGlobal"
    const val LEGACY = "android.hardware.input.InputManager"
  }
}
