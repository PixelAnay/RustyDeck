package com.projectfuel.rustydeck

import android.content.ContentProvider
import android.content.ContentValues
import android.database.Cursor
import android.database.MatrixCursor
import android.net.Uri

/**
 * Key exchange endpoint for the USB link (BLUEPRINT 8.2). The manifest guards it with
 * android.permission.DUMP, which only the adb shell holds, so other apps cannot read the key.
 *
 *   adb shell content query  --uri content://com.projectfuel.rustydeck.key/key
 *   adb shell content insert --uri content://com.projectfuel.rustydeck.key/pin --bind pin:s:<sha256 hex>
 */
class UsbKeyProvider : ContentProvider() {
    override fun onCreate(): Boolean = true

    override fun query(uri: Uri, projection: Array<String>?, selection: String?, selectionArgs: Array<String>?, sortOrder: String?): Cursor? {
        val store = PinStore(context ?: return null)
        val cursor = MatrixCursor(arrayOf("package", "key", "pin"))
        cursor.addRow(arrayOf<Any?>(context?.packageName, store.deviceKey(), store.usbPin()))
        return cursor
    }

    override fun insert(uri: Uri, values: ContentValues?): Uri? {
        val ctx = context ?: return null
        val pin = values?.getAsString("pin")
        require(PinStore(ctx).setUsbPin(pin ?: "")) { "pin must be 64 hex characters" }
        return uri
    }

    override fun getType(uri: Uri): String = "vnd.android.cursor.item/vnd.com.projectfuel.rustydeck.key"
    override fun delete(uri: Uri, selection: String?, selectionArgs: Array<String>?): Int = 0
    override fun update(uri: Uri, values: ContentValues?, selection: String?, selectionArgs: Array<String>?): Int = 0
}
