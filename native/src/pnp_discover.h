#pragma once

#include "common.h"
#include <vector>

namespace hs {

std::vector<PairedDevice> EnumPairedAudioDevices(const std::string& preferred_mac = {});
std::string FormatDiscoveryReport(const std::vector<PairedDevice>& devs);

}  // namespace hs
