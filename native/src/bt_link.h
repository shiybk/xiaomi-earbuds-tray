#pragma once

#include "common.h"
#include "protocol.h"

#include <memory>
#include <string>
#include <vector>

typedef struct HWND__* HWND;

namespace hs {

class BluetoothLink {
public:
    BluetoothLink();
    ~BluetoothLink();
    BluetoothLink(const BluetoothLink&) = delete;
    BluetoothLink& operator=(const BluetoothLink&) = delete;

    void Start(HWND notify_hwnd, const PersistedConfig& initial_cfg);
    void Stop();

    void SetPanelVisible(bool visible);
    void RefreshNow();
    void SelectDevice(uint64_t mac);
    void Rediscover();

    void SetAncMode(int mode, int level, bool use_cfg);
    void SetEqMode(int eq);
    void SetGameMode(bool on);
    void SetMultipoint(bool on);

    HeadsetSnapshot GetSnapshot() const;
    std::vector<PairedDevice> GetPairedDevices() const;
    std::string FormatDiagnostics() const;

private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

}  // namespace hs
