package org.labely.app.net

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import org.labely.app.ble.GateStep
import org.labely.app.engine.NetworkProblem

/**
 * The local-network permission of Android 17 (#185). From API 37 an app that targets it may
 * only open a socket to an address on the local network once the user has granted
 * `ACCESS_LOCAL_NETWORK`; without it a TCP connect just times out. Older versions have no such
 * permission, and asking for it there would always be refused.
 */
object LocalNetwork {
    /** The first Android version that enforces the permission. */
    const val SINCE_SDK = 37

    const val PERMISSION = Manifest.permission.ACCESS_LOCAL_NETWORK

    fun granted(context: Context): Boolean = context.checkSelfPermission(PERMISSION) == PackageManager.PERMISSION_GRANTED
}

/** Whether connecting to [address] needs the local-network permission: a `tcp:` printer from Android 17. */
fun needsLocalNetwork(address: String, sdk: Int = Build.VERSION.SDK_INT): Boolean =
    sdk >= LocalNetwork.SINCE_SDK && address.startsWith("tcp:")

/** The next step before connecting to [address]: ask for the permission, or nothing. */
fun localNetworkStep(address: String, granted: Boolean, sdk: Int = Build.VERSION.SDK_INT): GateStep =
    if (needsLocalNetwork(address, sdk) && !granted) GateStep.ASK_PERMISSION else GateStep.READY

/**
 * What to tell the user when [step] was asked for and refused, or could not be asked for;
 * null for a step that is not a question.
 */
fun localNetworkRefusal(step: GateStep): NetworkProblem? = if (step == GateStep.ASK_PERMISSION) NetworkProblem.DENIED else null

/** Why the printer at [address] cannot be reached over the network now, or null when nothing the shell knows stops it. */
fun localNetworkProblem(context: Context, address: String): NetworkProblem? =
    localNetworkRefusal(localNetworkStep(address, LocalNetwork.granted(context)))
