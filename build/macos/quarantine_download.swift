// Use the documented download quarantine API, not undocumented xattr flag values.
import Foundation
import CoreServices

var file = URL(fileURLWithPath: CommandLine.arguments[1])
var values = URLResourceValues()
values.quarantineProperties = [
    kLSQuarantineTypeKey as String: kLSQuarantineTypeOtherDownload as String,
    kLSQuarantineAgentNameKey as String: "Hiewbie native verification",
    kLSQuarantineTimeStampKey as String: Date(),
    kLSQuarantineOriginURLKey as String: URL(string: "https://github.com/stokaro/hiewbie/actions/runs/47514655460")!
]
try file.setResourceValues(values)
let observed = try file.resourceValues(forKeys: [.quarantinePropertiesKey])
guard let quarantine = observed.quarantineProperties, !quarantine.isEmpty else {
    fatalError("Download quarantine properties were not applied")
}
print("Applied and re-read documented download quarantine properties")
