package com.rustyfin.server

import android.graphics.Bitmap
import android.graphics.Color
import com.google.zxing.BarcodeFormat
import com.google.zxing.EncodeHintType
import com.google.zxing.qrcode.QRCodeWriter

/** Gera QR Code em bitmap para conectar TVs e outros dispositivos ao servidor. */
internal object QrCode {
    fun gerar(conteudo: String, tamanhoPx: Int): Bitmap? {
        if (conteudo.isBlank() || tamanhoPx <= 0) return null
        return try {
            val hints = mapOf(EncodeHintType.MARGIN to 1)
            val matriz = QRCodeWriter().encode(
                conteudo,
                BarcodeFormat.QR_CODE,
                tamanhoPx,
                tamanhoPx,
                hints
            )
            val pixels = IntArray(tamanhoPx * tamanhoPx)
            for (y in 0 until tamanhoPx) {
                val offset = y * tamanhoPx
                for (x in 0 until tamanhoPx) {
                    pixels[offset + x] = if (matriz.get(x, y)) Color.BLACK else Color.WHITE
                }
            }
            Bitmap.createBitmap(tamanhoPx, tamanhoPx, Bitmap.Config.ARGB_8888).apply {
                setPixels(pixels, 0, tamanhoPx, 0, 0, tamanhoPx, tamanhoPx)
            }
        } catch (_: Exception) {
            null
        }
    }
}
