package app.nyx.crypto

import expo.modules.kotlin.modules.Module
import expo.modules.kotlin.modules.ModuleDefinition

class CryptoModule : Module() {
  override fun definition() = ModuleDefinition {
    Name("NyxCrypto")

    Function("open") { key: ByteArray, data: ByteArray -> SecretBox.open(key, data) }

    Function("seal") { key: ByteArray, nonce: ByteArray, plain: ByteArray -> SecretBox.seal(key, nonce, plain) }
  }
}
