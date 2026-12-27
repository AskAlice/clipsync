package dev.clipsync;
import dev.clipsync.IClipListener;
interface IClipShell {
    void watch(IClipListener listener) = 1;
    void destroy() = 16777114; // transaction id Shizuku calls to stop the process
}
