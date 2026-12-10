package com.skyline.gcs.vendor

import android.content.Context
import com.skyline.gcs.core.CoreRepository

data class VendorLink(val label: String, val connect: (Context, CoreRepository) -> Boolean)

object VendorLinks {
    val options: List<VendorLink> = listOf(
        VendorLink("DJI aircraft (MSDK V5)") { ctx, repo -> DjiVehicleAdapter.start(ctx, repo) },
    )
}
