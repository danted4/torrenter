package com.danted4.torrenter

import org.junit.Assert.assertTrue
import org.junit.Test

class LinksTest {
    /**
     * Android's PathParser misreads packed numbers and arc flags ("0 00-.07"),
     * which garbled the Discord mark. Every token must stand alone: a single
     * command letter or a whole number, with arc flags as their own token.
     */
    @Test
    fun markPathsSpellOutEveryNumber() {
        val number = Regex("-?\\d+(\\.\\d+)?")
        for (mark in listOf(Links.GITHUB_MARK, Links.DISCORD_MARK)) {
            for (token in mark.split(' ')) {
                val ok = (token.length == 1 && token[0].isLetter()) || number.matches(token)
                assertTrue("bad path token '$token'", ok)
            }
        }
    }

    @Test
    fun linksStayTheSameAsDesktopAndIos() {
        assertTrue(Links.GITHUB == "https://github.com/danted4/torrenter/issues")
        assertTrue(Links.DISCORD == "https://discord.gg/m2DGuDDx3b")
    }
}
