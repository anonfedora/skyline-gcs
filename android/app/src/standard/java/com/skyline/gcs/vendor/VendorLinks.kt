package com.skyline.gcs.vendor

import android.content.Context
import com.skyline.gcs.core.CoreRepository

/** Extra connection options contributed by a product flavor. The standard build has none. */
data class VendorLink(val label: String, val connect: (Context, CoreRepository) -> Boolean)

object VendorLinks {
    val options: List<VendorLink> = emptyList()
}
