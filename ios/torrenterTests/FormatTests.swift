import XCTest

@testable import torrenter

final class FormatTests: XCTestCase {
    func testTitlePartsLinkTheExactReleaseAndTheOwner() {
        let parts = titleParts()
        XCTAssertEqual(parts.name, "torrenter")
        XCTAssertEqual(parts.owner, "danted4")
        XCTAssertTrue(parts.version.hasPrefix("v"))
        XCTAssertEqual(parts.ownerUrl, "https://github.com/danted4")
        XCTAssertEqual(parts.releaseUrl, "https://github.com/danted4/torrenter/releases/tag/\(parts.version)")
        XCTAssertNotNil(URL(string: parts.releaseUrl))
    }

    func testFormatsZeroAndKnownSizes() {
        XCTAssertEqual(formatSize(0), "0.00 B")
        XCTAssertEqual(formatSize(512), "512.00 B")
        XCTAssertEqual(formatSize(1024), "1.00 KB")
        XCTAssertEqual(formatSize(1024 * 1024), "1.000 MB")
        XCTAssertEqual(formatSize(1024 * 1024 * 1024), "1.0000 GB")
    }

    func testFormatsSpeedAndEtaUnits() {
        XCTAssertEqual(formatSpeed(0), "0.00 B/s")
        XCTAssertEqual(formatSpeed(.nan), "0.00 B/s")
        XCTAssertEqual(formatSpeed(1024), "1.00 KB/s")
        XCTAssertEqual(formatEta(nil), "N/A")
        XCTAssertEqual(formatEta(1), "1 second")
        XCTAssertEqual(formatEta(2), "2 seconds")
        XCTAssertEqual(formatEta(60), "1 minute")
        XCTAssertEqual(formatEta(3600), "1 hour")
        XCTAssertEqual(formatEta(86_400), "1 day")
    }

    private func job(
        kind: Kind,
        status: String,
        service: String? = nil,
        permille: UInt16 = 0,
        fileIndex: UInt32 = 0,
        fileCount: UInt32 = 0,
        account: String? = nil
    ) -> JobView {
        JobView(
            id: 1, kind: kind, source: "magnet:?xt=urn:btih:x", title: "x", status: status,
            downloaded: 0, total: 0, uploaded: 0, uploadBps: 0, peers: 3, speed: 0, upSpeed: 0,
            seed: false, dest: "/tmp", added: "2026-11-14", paused: false, finished: false,
            active: true, error: nil, service: service, remotePermille: permille,
            fileIndex: fileIndex, fileCount: fileCount, account: account
        )
    }

    func testDebridRowsShowPhasesWithoutPeers() {
        let fetching = job(kind: .debrid, status: "fetching", service: "torbox", permille: 452)
        XCTAssertTrue(jobIsFetching(fetching))
        XCTAssertEqual(jobBadge(fetching), "MAGNET → TorBox")
        XCTAssertEqual(jobStatsLine(fetching), "fetching  TorBox fetching 45.2%")
        XCTAssertEqual(jobBarFraction(fetching), 0.452)

        let downloading = job(kind: .debrid, status: "downloading", service: "torbox", fileIndex: 2, fileCount: 7)
        XCTAssertFalse(jobIsFetching(downloading))
        XCTAssertEqual(jobBadge(downloading), "HTTP · via TorBox")
        XCTAssertTrue(jobStatsLine(downloading).hasPrefix("downloading  file 2/7  D "))
        XCTAssertFalse(jobStatsLine(downloading).contains("peers"))

        let http = job(kind: .http, status: "downloading")
        XCTAssertFalse(jobStatsLine(http).contains("peers"))
        XCTAssertEqual(jobBadge(http), "HTTP")
        XCTAssertTrue(jobStatsLine(job(kind: .magnet, status: "downloading")).contains("peers 3"))
    }

    func testDebridRowsUseTheAccountName() {
        let names = ["torbox-1a2b3c": "work"]
        let fetching = job(kind: .debrid, status: "fetching", service: "torbox", permille: 100, account: "torbox-1a2b3c")
        XCTAssertEqual(jobBadge(fetching, names: names), "MAGNET → work")
        XCTAssertEqual(jobStatsLine(fetching, names: names), "fetching  work fetching 10.0%")
        // An unknown account (removed since) falls back to the provider.
        let orphan = job(kind: .debrid, status: "downloading", service: "torbox", account: "gone")
        XCTAssertEqual(jobBadge(orphan, names: names), "HTTP · via TorBox")
    }

    func testAPartialSelectionIsCountedOnTheRow() {
        XCTAssertEqual(filesHint(total: 0, selected: 0), "")
        XCTAssertEqual(filesHint(total: 1, selected: 1), "")
        XCTAssertEqual(filesHint(total: 20, selected: 20), "")
        XCTAssertEqual(filesHint(total: 20, selected: 4), "  4 of 20 files")
        XCTAssertEqual(filesHint(total: 20, selected: 0), "  no files selected")
        var magnet = job(kind: .magnet, status: "downloading")
        magnet.filesTotal = 20
        magnet.filesSelected = 4
        XCTAssertTrue(jobStatsLine(magnet).hasSuffix("  4 of 20 files"))
        XCTAssertFalse(jobStatsLine(job(kind: .http, status: "downloading")).contains("files"))
    }

    func testFileSearchChecksAndToggles() {
        XCTAssertTrue(fileMatches(folder: "Season 1", name: "E05.mkv", query: "e05"))
        XCTAssertTrue(fileMatches(folder: "Season 1", name: "E05.mkv", query: "season"))
        XCTAssertTrue(fileMatches(folder: "", name: "readme.nfo", query: "  "))
        XCTAssertFalse(fileMatches(folder: "Season 1", name: "E05.mkv", query: "E06"))
        XCTAssertEqual(checkOf(selected: 0, total: 3), .off)
        XCTAssertEqual(checkOf(selected: 2, total: 3), .some)
        XCTAssertEqual(checkOf(selected: 3, total: 3), .on)
        XCTAssertEqual(checkOf(selected: 0, total: 0), .off)
        XCTAssertEqual(toggledFiles([3, 0], [1], on: true), [0, 1, 3])
        XCTAssertEqual(toggledFiles([3, 0, 1], [0, 1], on: false), [3])
        XCTAssertEqual(fileFraction(have: 0, size: 0), 1)
        XCTAssertEqual(fileFraction(have: 5, size: 10), 0.5)
        XCTAssertEqual(fileFraction(have: 20, size: 10), 1)
    }

    func testWaitingPhasesShowAnIndeterminateBar() {
        XCTAssertNil(jobBarFraction(job(kind: .magnet, status: "fetching metadata")))
        XCTAssertNil(jobBarFraction(job(kind: .magnet, status: "connecting to peers")))
    }

    func testDownloadsAtOnceStayInRange() {
        XCTAssertEqual(Prefs.clampMaxDownloads(0), 1)
        XCTAssertEqual(Prefs.clampMaxDownloads(4), 4)
        XCTAssertEqual(Prefs.clampMaxDownloads(99), 8)
    }

    func testSpeedLimitZeroIsOff() {
        XCTAssertNil(Prefs.speedLimitArg(0))
        XCTAssertEqual(Prefs.speedLimitArg(5120), 5120)
    }
}
