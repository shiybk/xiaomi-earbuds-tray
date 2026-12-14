#pragma once

#include "common.h"

#include <cstdint>
#include <memory>
#include <vector>

typedef void* HANDLE;
typedef struct HWND__* HWND;

namespace hs {

class BleGattSession {
public:
    BleGattSession();
    ~BleGattSession();
    BleGattSession(const BleGattSession&) = delete;
    BleGattSession& operator=(const BleGattSession&) = delete;

    bool Connect(uint64_t bt_addr, const std::string& device_name, HANDLE wake_event);
    bool SendFrame(const std::vector<uint8_t>& frame);
    std::vector<uint8_t> PopReceived();
    bool IsConnected() const;
    void Close();

private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

class SmtcService {
public:
    SmtcService();
    ~SmtcService();
    SmtcService(const SmtcService&) = delete;
    SmtcService& operator=(const SmtcService&) = delete;

    void Start(HWND notify_hwnd);
    void Stop();
    void SetVisible(bool visible);
    void Wake();
    MediaSnapshot GetSnapshot() const;

private:
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

}  // namespace hs
