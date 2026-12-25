package com.rustyfin.server

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.ConnectivityManager
import android.net.LinkProperties
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.BatteryManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import androidx.annotation.RequiresApi
import androidx.core.content.ContextCompat
import java.net.Inet4Address

/** Monitora também a rede local sem internet quando os dados móveis são a rede padrão. */
internal class AmbienteServidor(
    private val contexto: Context,
    private val endereco: (String) -> Unit,
    private val energia: (Int, Float?, Boolean, Boolean) -> Unit
) {
    private val conexoes = contexto.getSystemService(ConnectivityManager::class.java)
    private val redes = linkedMapOf<Network, String>()
    private var nivel = -1
    private var temperatura: Float? = null
    private var conectado = false
    private var bateriaQuente = false
    private var alertaSistema = false
    private var termico: MonitorTermico? = null
    private var ativo = false

    private val rede = object : ConnectivityManager.NetworkCallback() {
        override fun onLinkPropertiesChanged(network: Network, props: LinkProperties) {
            if (!ativo) return
            val ip = props.linkAddresses.map { it.address }.firstOrNull {
                it is Inet4Address && !it.isLoopbackAddress && !it.isLinkLocalAddress
            }?.hostAddress
            if (ip == null) redes.remove(network) else redes[network] = ip
            endereco(redes.values.lastOrNull() ?: "127.0.0.1")
        }

        override fun onLost(network: Network) {
            if (ativo && redes.remove(network) != null) {
                endereco(redes.values.lastOrNull() ?: "127.0.0.1")
            }
        }
    }

    private val bateria = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = atualizar(intent)
    }

    private fun atualizar(intent: Intent) {
        if (!ativo) return
        val escala = intent.getIntExtra(BatteryManager.EXTRA_SCALE, -1)
        val carga = intent.getIntExtra(BatteryManager.EXTRA_LEVEL, -1)
        nivel = if (escala > 0 && carga in 0..escala) carga * 100 / escala else -1
        conectado = intent.getIntExtra(BatteryManager.EXTRA_PLUGGED, 0) != 0
        temperatura = if (intent.hasExtra(BatteryManager.EXTRA_TEMPERATURE)) {
            intent.getIntExtra(BatteryManager.EXTRA_TEMPERATURE, 0) / 10f
        } else null
        // Histerese para evitar alternância rápida entre os perfis.
        temperatura?.let { bateriaQuente = if (bateriaQuente) it > 42f else it >= 45f }
        notificarEnergia()
    }

    private fun notificarEnergia() {
        if (ativo) energia(nivel, temperatura, conectado, bateriaQuente || alertaSistema)
    }

    fun iniciar() {
        ativo = true
        val pedido = NetworkRequest.Builder()
            .addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
            .addTransportType(NetworkCapabilities.TRANSPORT_ETHERNET)
            .build()
        conexoes.registerNetworkCallback(pedido, rede, Handler(Looper.getMainLooper()))
        ContextCompat.registerReceiver(
            contexto, bateria, IntentFilter(Intent.ACTION_BATTERY_CHANGED),
            ContextCompat.RECEIVER_NOT_EXPORTED
        )?.let(::atualizar)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            termico = MonitorTermico(contexto.getSystemService(PowerManager::class.java)) {
                alertaSistema = it
                notificarEnergia()
            }
        }
    }

    fun encerrar() {
        ativo = false
        conexoes.unregisterNetworkCallback(rede)
        contexto.unregisterReceiver(bateria)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) termico?.encerrar()
    }
}

@RequiresApi(Build.VERSION_CODES.Q)
private class MonitorTermico(private val gestor: PowerManager, notificar: (Boolean) -> Unit) {
    private val ouvinte = PowerManager.OnThermalStatusChangedListener {
        notificar(it >= PowerManager.THERMAL_STATUS_SEVERE)
    }

    init {
        gestor.addThermalStatusListener(ouvinte)
    }

    fun encerrar() = gestor.removeThermalStatusListener(ouvinte)
}
