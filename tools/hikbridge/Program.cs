using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;
using System.Threading;

namespace HikBridge
{
    internal static class NativeSdk
    {
        public const int NET_DVR_SYSHEAD = 1;
        public const int NET_DVR_STREAMDATA = 2;
        public const int NET_SDK_INIT_CFG_SDK_PATH = 2;

        public delegate void fRealDataCallBack_V30(
            int lRealHandle,
            uint dwDataType,
            IntPtr pBuffer,
            uint dwBufSize,
            IntPtr pUser
        );

        public delegate void DecCBFun(
            int nPort,
            IntPtr pBuf,
            int nSize,
            ref FRAME_INFO pFrameInfo,
            IntPtr nUser,
            int nReserved2
        );

        [StructLayout(LayoutKind.Sequential)]
        public struct FRAME_INFO
        {
            public int nWidth;
            public int nHeight;
            public int nStamp;
            public int nType;
            public int nFrameRate;
            public uint dwFrameNum;
        }

        [StructLayout(LayoutKind.Sequential)]
        public struct NET_DVR_LOCAL_SDK_PATH
        {
            [MarshalAs(UnmanagedType.ByValArray, SizeConst = 256)]
            public byte[] sPath;
            [MarshalAs(UnmanagedType.ByValArray, SizeConst = 128)]
            public byte[] byRes;
        }

        [StructLayout(LayoutKind.Sequential)]
        public struct NET_DVR_DEVICEINFO_V30
        {
            [MarshalAs(UnmanagedType.ByValArray, SizeConst = 48)]
            public byte[] sSerialNumber;
            public byte byAlarmInPortNum;
            public byte byAlarmOutPortNum;
            public byte byDiskNum;
            public byte byDVRType;
            public byte byChanNum;
            public byte byStartChan;
            public byte byAudioChanNum;
            public byte byIPChanNum;
            public byte byZeroChanNum;
            public byte byMainProto;
            public byte bySubProto;
            public byte bySupport;
            public byte bySupport1;
            public byte bySupport2;
            public ushort wDevType;
            public byte bySupport3;
            public byte byMultiStreamProto;
            public byte byStartDChan;
            public byte byStartDTalkChan;
            public byte byHighDChanNum;
            public byte bySupport4;
            public byte byLanguageType;
            public byte byVoiceInChanNum;
            public byte byStartVoiceInChanNo;
            public byte bySupport5;
            public byte bySupport6;
            public byte byMirrorChanNum;
            public ushort wStartMirrorChanNo;
            public byte bySupport7;
            public byte byRes2;
        }

        [StructLayout(LayoutKind.Sequential, Pack = 1)]
        public struct NET_DVR_USER_LOGIN_INFO
        {
            [MarshalAs(UnmanagedType.ByValArray, SizeConst = 129)]
            public byte[] sDeviceAddress;
            public byte byUseTransport;
            public ushort wPort;
            [MarshalAs(UnmanagedType.ByValArray, SizeConst = 64)]
            public byte[] sUserName;
            [MarshalAs(UnmanagedType.ByValArray, SizeConst = 64)]
            public byte[] sPassword;
            public IntPtr cbLoginResult;
            public IntPtr pUser;
            public int bUseAsynLogin;
            public byte byProxyType;
            public byte byUseUTCTime;
            public byte byLoginMode;
            public byte byHttps;
            public int iProxyID;
            public byte byVerifyMode;
            [MarshalAs(UnmanagedType.ByValArray, SizeConst = 119)]
            public byte[] byRes3;
        }

        [StructLayout(LayoutKind.Sequential, Pack = 1)]
        public struct NET_DVR_DEVICEINFO_V40
        {
            public NET_DVR_DEVICEINFO_V30 struDeviceV30;
            public byte bySupportLock;
            public byte byRetryLoginTime;
            public byte byPasswordLevel;
            public byte byProxyType;
            public uint dwSurplusLockTime;
            public byte byCharEncodeType;
            public byte bySupportDev5;
            public byte bySupport;
            public byte byLoginMode;
            [MarshalAs(UnmanagedType.ByValArray, SizeConst = 252)]
            public byte[] byRes2;
        }

        [StructLayout(LayoutKind.Sequential)]
        public struct NET_DVR_XML_CONFIG_INPUT
        {
            public uint dwSize;
            public IntPtr lpRequestUrl;
            public uint dwRequestUrlLen;
            public IntPtr lpInBuffer;
            public uint dwInBufferSize;
            public uint dwRecvTimeOut;
            [MarshalAs(UnmanagedType.ByValArray, SizeConst = 32)]
            public byte[] byRes;
        }

        [StructLayout(LayoutKind.Sequential)]
        public struct NET_DVR_XML_CONFIG_OUTPUT
        {
            public uint dwSize;
            public IntPtr lpOutBuffer;
            public uint dwOutBufferSize;
            public uint dwReturnedXMLSize;
            public IntPtr lpStatusBuffer;
            public uint dwStatusSize;
            [MarshalAs(UnmanagedType.ByValArray, SizeConst = 32)]
            public byte[] byRes;
        }

        [StructLayout(LayoutKind.Sequential)]
        public struct NET_DVR_PREVIEWINFO
        {
            public int lChannel;
            public uint dwStreamType;
            public uint dwLinkMode;
            public IntPtr hPlayWnd;
            public uint bBlocked;
            public uint bPassbackRecord;
            public byte byPreviewMode;
            [MarshalAs(UnmanagedType.ByValArray, SizeConst = 32)]
            public byte[] byStreamID;
            public byte byProtoType;
            public byte byRes1;
            public byte byVideoCodingType;
            public uint dwDisplayBufNum;
            public byte byNPQMode;
            [MarshalAs(UnmanagedType.ByValArray, SizeConst = 215)]
            public byte[] byRes;
        }

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        public static extern bool SetDllDirectory(string lpPathName);

        public const uint TH32CS_SNAPPROCESS = 0x00000002;
        public const uint SYNCHRONIZE = 0x00100000;
        public const uint INFINITE = 0xFFFFFFFF;

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Auto)]
        public struct PROCESSENTRY32
        {
            public uint dwSize;
            public uint cntUsage;
            public uint th32ProcessID;
            public IntPtr th32DefaultHeapID;
            public uint th32ModuleID;
            public uint cntThreads;
            public uint th32ParentProcessID;
            public int pcPriClassBase;
            public uint dwFlags;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 260)]
            public string szExeFile;
        }

        [DllImport("kernel32.dll", SetLastError = true)]
        public static extern IntPtr CreateToolhelp32Snapshot(uint dwFlags, uint th32ProcessID);

        [DllImport("kernel32.dll", CharSet = CharSet.Auto, SetLastError = true)]
        public static extern bool Process32First(IntPtr hSnapshot, ref PROCESSENTRY32 lppe);

        [DllImport("kernel32.dll", CharSet = CharSet.Auto, SetLastError = true)]
        public static extern bool Process32Next(IntPtr hSnapshot, ref PROCESSENTRY32 lppe);

        [DllImport("kernel32.dll", SetLastError = true)]
        public static extern IntPtr OpenProcess(uint dwDesiredAccess, bool bInheritHandle, uint dwProcessId);

        [DllImport("kernel32.dll", SetLastError = true)]
        public static extern uint WaitForSingleObject(IntPtr hHandle, uint dwMilliseconds);

        [DllImport("kernel32.dll", SetLastError = true)]
        public static extern bool CloseHandle(IntPtr hObject);

        [DllImport("HCNetSDK.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool NET_DVR_SetSDKInitCfg(int enumType, ref NET_DVR_LOCAL_SDK_PATH lpInBuff);

        [DllImport("HCNetSDK.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool NET_DVR_Init();

        [DllImport("HCNetSDK.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool NET_DVR_Cleanup();

        [DllImport("HCNetSDK.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern uint NET_DVR_GetLastError();

        [DllImport("HCNetSDK.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool NET_DVR_SetConnectTime(uint dwWaitTime, uint dwTryTimes);

        [DllImport("HCNetSDK.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool NET_DVR_SetReconnect(uint dwInterval, int bEnableRecon);

        [DllImport("HCNetSDK.dll", CallingConvention = CallingConvention.StdCall, CharSet = CharSet.Ansi)]
        public static extern bool NET_DVR_SetLogToFile(int nLogLevel, string strLogDir, bool bAutoDel);

        [DllImport("HCNetSDK.dll", CallingConvention = CallingConvention.StdCall, CharSet = CharSet.Ansi)]
        public static extern int NET_DVR_Login_V30(
            string sDVRIP,
            ushort wDVRPort,
            string sUserName,
            string sPassword,
            ref NET_DVR_DEVICEINFO_V30 lpDeviceInfo
        );

        [DllImport("HCNetSDK.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern int NET_DVR_Login_V40(
            ref NET_DVR_USER_LOGIN_INFO pLoginInfo,
            ref NET_DVR_DEVICEINFO_V40 lpDeviceInfo
        );

        [DllImport("HCNetSDK.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool NET_DVR_Logout(int lUserID);

        [DllImport("HCNetSDK.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern int NET_DVR_RealPlay_V40(
            int lUserID,
            ref NET_DVR_PREVIEWINFO lpPreviewInfo,
            fRealDataCallBack_V30 cbRealDataCallBack,
            IntPtr pUser
        );

        [DllImport("HCNetSDK.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool NET_DVR_StopRealPlay(int lRealHandle);

        [DllImport("HCNetSDK.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool NET_DVR_MakeKeyFrame(int lUserID, int lChannel);

        [DllImport("HCNetSDK.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool NET_DVR_MakeKeyFrameSub(int lUserID, int lChannel);

        [DllImport("HCNetSDK.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool NET_DVR_STDXMLConfig(
            int lUserID,
            ref NET_DVR_XML_CONFIG_INPUT lpInputParam,
            ref NET_DVR_XML_CONFIG_OUTPUT lpOutputParam
        );

        [DllImport("PlayCtrl.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool PlayM4_GetPort(ref int nPort);

        [DllImport("PlayCtrl.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool PlayM4_FreePort(int nPort);

        [DllImport("PlayCtrl.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool PlayM4_SetStreamOpenMode(int nPort, uint nMode);

        [DllImport("PlayCtrl.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool PlayM4_SetDisplayBuf(int nPort, uint nNum);

        [DllImport("PlayCtrl.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool PlayM4_OpenStream(int nPort, IntPtr pFileHeadBuf, uint nSize, uint nBufPoolSize);

        [DllImport("PlayCtrl.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool PlayM4_CloseStream(int nPort);

        [DllImport("PlayCtrl.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool PlayM4_Play(int nPort, IntPtr hWnd);

        [DllImport("PlayCtrl.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool PlayM4_Stop(int nPort);

        [DllImport("PlayCtrl.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool PlayM4_InputData(int nPort, byte[] pBuf, uint nSize);

        [DllImport("PlayCtrl.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool PlayM4_SetJpegQuality(int nQuality);

        [DllImport("PlayCtrl.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool PlayM4_GetJPEG(int nPort, IntPtr pJpeg, uint nBufSize, ref uint pJpegSize);

        [DllImport("PlayCtrl.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool PlayM4_SetSecretKey(int nPort, int lKeyType, byte[] pSecretKey, int lKeyLen);

        [DllImport("PlayCtrl.dll", CallingConvention = CallingConvention.StdCall)]
        public static extern bool PlayM4_SetDecCallBackMend(int nPort, DecCBFun DecCBFun, IntPtr nUser);
    }

    internal enum ExtractorMode
    {
        Pending = 0,
        DirectAnnexB = 1,
        PlayCtrlMjpeg = 2
    }

    internal sealed class StreamExtractor
    {
        private readonly Stream _stdout;
        private readonly bool _forceMjpeg;
        private readonly string _secretKey;
        private readonly object _lock = new object();
        private ExtractorMode _mode = ExtractorMode.Pending;
        private byte[] _sysHead = null;
        private readonly List<byte[]> _pendingRawChunks = new List<byte[]>();
        private int _pendingRawBytes = 0;

        private byte[] _psBuf = new byte[0];
        private int _psLen = 0;
        private bool _psModeDecided = false;
        private bool _psPassthrough = false;
        private int _videoPesCount = 0;
        private byte[] _esSyncBuf = new byte[0];
        private int _esSyncLen = 0;

        private int _playPort = -1;
        private bool _playStarted = false;
        private NativeSdk.DecCBFun _decCallbackRef;
        private long _decodedFrames = 0;
        private long _lastEmittedFrame = 0;

        private readonly object _frameLock = new object();
        private byte[] _latestYuv = null;
        private int _latestYuvLen = 0;
        private int _latestWidth = 0;
        private int _latestHeight = 0;
        private long _latestFrameSeq = 0;
        private long _lastEmittedSeq = 0;
        private int _lastStamp = -1;
        private int _lastCaptureTick = 0;
        private readonly int _captureIntervalMs;
        private readonly bool _downscaleLarge;
        private readonly long _jpegQuality;
        private long _lastDecodedTicks = DateTime.UtcNow.Ticks;
        private volatile bool _playCtrlStartedOnce = false;
        private const uint FallbackJpegBufSize = 2 * 1024 * 1024;
        private IntPtr _fallbackJpegPtr = IntPtr.Zero;
        private byte[] _fallbackJpegBuf = null;

        private byte[] _workYuv = null;
        private byte[] _rgbBuf = null;
        private Bitmap _bmp = null;
        private int _bmpW = 0;
        private int _bmpH = 0;
        private MemoryStream _jpegStream = null;
        private ImageCodecInfo _jpegCodec = null;
        private EncoderParameters _jpegParams = null;

        private DateTime _lastDataUtc = DateTime.UtcNow;
        private volatile bool _pipeBroken = false;

        public StreamExtractor(Stream stdout, bool forceMjpeg, string secretKey, int captureIntervalMs, bool downscaleLarge, long jpegQuality)
        {
            _stdout = stdout;
            _forceMjpeg = forceMjpeg;
            _secretKey = secretKey ?? "";
            _captureIntervalMs = captureIntervalMs > 0 ? captureIntervalMs : 180;
            _downscaleLarge = downscaleLarge;
            _jpegQuality = jpegQuality > 0 ? jpegQuality : 65L;
        }

        public bool PipeBroken
        {
            get { return _pipeBroken; }
        }

        public bool PlayCtrlStarted
        {
            get { return _playCtrlStartedOnce; }
        }

        public DateTime LastDecodedUtc
        {
            get { return new DateTime(Interlocked.Read(ref _lastDecodedTicks), DateTimeKind.Utc); }
        }

        public bool IsMjpegMode
        {
            get
            {
                lock (_lock)
                {
                    return _mode == ExtractorMode.PlayCtrlMjpeg;
                }
            }
        }

        public DateTime LastDataUtc
        {
            get
            {
                lock (_lock)
                {
                    return _lastDataUtc;
                }
            }
        }

        public void SetSysHead(byte[] sysHead)
        {
            lock (_lock)
            {
                _lastDataUtc = DateTime.UtcNow;
                _sysHead = sysHead;
            }
        }

        public void Push(byte[] chunk, int count)
        {
            if (_pipeBroken || count <= 0) return;

            lock (_lock)
            {
                _lastDataUtc = DateTime.UtcNow;

                if (_mode == ExtractorMode.PlayCtrlMjpeg)
                {
                    FeedPlayCtrl(chunk, count);
                    return;
                }

                if (_mode == ExtractorMode.DirectAnnexB)
                {
                    ProcessDirectChunk(chunk, count);
                    return;
                }

                if (_forceMjpeg)
                {
                    _pendingRawChunks.Add(chunk);
                    _pendingRawBytes += count;
                    SwitchToPlayCtrlMjpeg();
                    return;
                }

                _pendingRawChunks.Add(chunk);
                _pendingRawBytes += count;

                ProcessDirectChunk(chunk, count);
            }
        }

        private void ProcessDirectChunk(byte[] chunk, int count)
        {
            if (!_psModeDecided && _psLen == 0)
            {
                if (count >= 4 && chunk[0] == 0x00 && chunk[1] == 0x00 && chunk[2] == 0x00 && chunk[3] == 0x01)
                {
                    _psModeDecided = true;
                    _psPassthrough = true;
                }
                else if (count >= 4 && chunk[0] == 0x00 && chunk[1] == 0x00 && chunk[2] == 0x01 && chunk[3] == 0xBA)
                {
                    _psModeDecided = true;
                    _psPassthrough = false;
                }
            }

            if (_psPassthrough)
            {
                EmitElementaryBytes(chunk, 0, count);
                return;
            }

            AppendToPsBuffer(chunk, count);
            ProcessPsBuffer();
        }

        private void AppendToPsBuffer(byte[] chunk, int count)
        {
            int needed = _psLen + count;
            if (_psBuf.Length < needed)
            {
                int newCap = Math.Max(needed, Math.Max(65536, _psBuf.Length * 2));
                byte[] next = new byte[newCap];
                if (_psLen > 0) Buffer.BlockCopy(_psBuf, 0, next, 0, _psLen);
                _psBuf = next;
            }
            Buffer.BlockCopy(chunk, 0, _psBuf, _psLen, count);
            _psLen += count;
        }

        private void ProcessPsBuffer()
        {
            int pos = 0;
            while (pos + 4 <= _psLen)
            {
                if (_psBuf[pos] != 0x00 || _psBuf[pos + 1] != 0x00 || _psBuf[pos + 2] != 0x01)
                {
                    pos++;
                    continue;
                }

                if (!_psModeDecided && _psBuf[pos + 3] == 0xBA)
                {
                    _psModeDecided = true;
                    _psPassthrough = false;
                }

                byte code = _psBuf[pos + 3];

                if (code == 0xBA)
                {
                    if (pos + 14 > _psLen) break;
                    int stuffing = _psBuf[pos + 13] & 0x07;
                    int packLen = 14 + stuffing;
                    if (pos + packLen > _psLen) break;
                    pos += packLen;
                    continue;
                }

                if (code == 0xB9)
                {
                    pos += 4;
                    continue;
                }

                if (code >= 0xE0 && code <= 0xEF)
                {
                    if (pos + 9 > _psLen) break;
                    int pesLen = (_psBuf[pos + 4] << 8) | _psBuf[pos + 5];
                    int pesHdrDataLen = _psBuf[pos + 8];
                    int hdrTotal = 9 + pesHdrDataLen;
                    if (pos + hdrTotal > _psLen) break;

                    if (pesLen == 0)
                    {
                        int nextStart = FindNextPsPacket(_psBuf, pos + hdrTotal, _psLen);
                        if (nextStart < 0) break;
                        _videoPesCount++;
                        int payloadLen = nextStart - (pos + hdrTotal);
                        if (payloadLen > 0)
                        {
                            EmitElementaryBytes(_psBuf, pos + hdrTotal, payloadLen);
                        }
                        pos = nextStart;
                        continue;
                    }

                    int packetEnd = pos + 6 + pesLen;
                    if (packetEnd > _psLen) break;

                    _videoPesCount++;
                    int len = packetEnd - (pos + hdrTotal);
                    if (len > 0)
                    {
                        EmitElementaryBytes(_psBuf, pos + hdrTotal, len);
                    }
                    pos = packetEnd;
                    continue;
                }

                if (code == 0xBB || code == 0xBC || code == 0xBD || code == 0xBE || code == 0xBF ||
                    (code >= 0xC0 && code <= 0xDF) || code >= 0xF0)
                {
                    if (pos + 6 > _psLen) break;
                    int pktLen = (_psBuf[pos + 4] << 8) | _psBuf[pos + 5];
                    int total = 6 + pktLen;
                    if (pktLen == 0)
                    {
                        int nextStart = FindNextPsPacket(_psBuf, pos + 6, _psLen);
                        if (nextStart < 0) break;
                        pos = nextStart;
                        continue;
                    }
                    if (pos + total > _psLen) break;
                    pos += total;
                    continue;
                }

                pos++;
            }

            if (pos > 0)
            {
                int remaining = _psLen - pos;
                if (remaining > 0)
                {
                    Buffer.BlockCopy(_psBuf, pos, _psBuf, 0, remaining);
                }
                _psLen = remaining;
            }
        }

        private static int FindNextPsPacket(byte[] buf, int start, int len)
        {
            for (int i = start; i + 4 <= len; i++)
            {
                if (buf[i] == 0x00 && buf[i + 1] == 0x00 && buf[i + 2] == 0x01)
                {
                    byte c = buf[i + 3];
                    if (c == 0xBA || c == 0xBB || c == 0xBC || c == 0xBD || (c >= 0xC0 && c <= 0xEF))
                    {
                        return i;
                    }
                }
            }
            return -1;
        }

        private void EmitElementaryBytes(byte[] data, int offset, int count)
        {
            if (_mode == ExtractorMode.PlayCtrlMjpeg)
            {
                return;
            }

            if (_mode == ExtractorMode.DirectAnnexB)
            {
                WriteStdout(data, offset, count);
                return;
            }

            int needed = _esSyncLen + count;
            if (_esSyncBuf.Length < needed)
            {
                int newCap = Math.Max(needed, Math.Max(65536, _esSyncBuf.Length * 2));
                byte[] next = new byte[newCap];
                if (_esSyncLen > 0) Buffer.BlockCopy(_esSyncBuf, 0, next, 0, _esSyncLen);
                _esSyncBuf = next;
            }
            Buffer.BlockCopy(data, offset, _esSyncBuf, _esSyncLen, count);
            _esSyncLen += count;

            bool hasProprietaryNal;
            int syncIdx = FindValidStandardSyncOffset(_esSyncBuf, _esSyncLen, out hasProprietaryNal);
            if (syncIdx >= 0)
            {
                _mode = ExtractorMode.DirectAnnexB;
                _pendingRawChunks.Clear();
                _pendingRawBytes = 0;
                int outLen = _esSyncLen - syncIdx;
                if (outLen > 0)
                {
                    WriteStdout(_esSyncBuf, syncIdx, outLen);
                }
                _esSyncBuf = new byte[0];
                _esSyncLen = 0;
                return;
            }

            if (hasProprietaryNal || _videoPesCount >= 8 || _esSyncLen >= 131072 || _pendingRawBytes >= 262144)
            {
                SwitchToPlayCtrlMjpeg();
            }
        }

        private static bool IsValidH264Profile(byte profileIdc)
        {
            switch (profileIdc)
            {
                case 66:
                case 77:
                case 88:
                case 100:
                case 110:
                case 122:
                case 144:
                case 244:
                    return true;
                default:
                    return false;
            }
        }

        private static int FindValidStandardSyncOffset(byte[] buf, int len, out bool hasProprietaryNal)
        {
            hasProprietaryNal = false;
            int firstSyncIdx = -1;
            bool isH265 = false;
            bool hasValidSlice = false;

            for (int i = 0; i + 7 < len; i++)
            {
                if (buf[i] == 0x00 && buf[i + 1] == 0x00 && buf[i + 2] == 0x00 && buf[i + 3] == 0x01)
                {
                    byte nal0 = buf[i + 4];
                    if ((nal0 & 0x80) != 0)
                    {
                        hasProprietaryNal = true;
                        return -1;
                    }

                    int h264Type = nal0 & 0x1F;
                    if (firstSyncIdx < 0 && h264Type == 7)
                    {
                        if (IsValidH264Profile(buf[i + 5]))
                        {
                            firstSyncIdx = i;
                            isH265 = false;
                            continue;
                        }
                        hasProprietaryNal = true;
                        return -1;
                    }

                    if (firstSyncIdx < 0 && nal0 == 0x40 && buf[i + 5] == 0x01)
                    {
                        byte b2 = buf[i + 6];
                        byte b3 = buf[i + 7];
                        if ((b2 & 0x0C) == 0x0C && (b3 == 0x01 || b3 == 0xFF))
                        {
                            firstSyncIdx = i;
                            isH265 = true;
                            continue;
                        }
                        hasProprietaryNal = true;
                        return -1;
                    }

                    if (firstSyncIdx >= 0)
                    {
                        if (!isH265 && (h264Type == 5 || h264Type == 1))
                        {
                            hasValidSlice = true;
                        }
                        else if (isH265)
                        {
                            int h265Type = (nal0 >> 1) & 0x3F;
                            if (h265Type <= 21) hasValidSlice = true;
                        }
                    }
                }
            }
            return (firstSyncIdx >= 0 && hasValidSlice) ? firstSyncIdx : -1;
        }

        private void SwitchToPlayCtrlMjpeg()
        {
            if (_mode == ExtractorMode.PlayCtrlMjpeg) return;
            _mode = ExtractorMode.PlayCtrlMjpeg;
            _esSyncBuf = new byte[0];
            _esSyncLen = 0;
            _psBuf = new byte[0];
            _psLen = 0;

            int port = -1;
            if (!NativeSdk.PlayM4_GetPort(ref port))
            {
                Console.Error.WriteLine("PlayM4_GetPort falhou.");
                _pipeBroken = true;
                return;
            }
            _playPort = port;
            NativeSdk.PlayM4_SetStreamOpenMode(_playPort, 0);

            IntPtr headPtr = IntPtr.Zero;
            uint headLen = 0;
            if (_sysHead != null && _sysHead.Length > 0)
            {
                headLen = (uint)_sysHead.Length;
                headPtr = Marshal.AllocHGlobal(_sysHead.Length);
                Marshal.Copy(_sysHead, 0, headPtr, _sysHead.Length);
            }

            bool opened;
            try
            {
                opened = NativeSdk.PlayM4_OpenStream(_playPort, headPtr, headLen, 2 * 1024 * 1024);
            }
            finally
            {
                if (headPtr != IntPtr.Zero) Marshal.FreeHGlobal(headPtr);
            }

            if (!opened)
            {
                Console.Error.WriteLine("PlayM4_OpenStream falhou.");
                _pipeBroken = true;
                return;
            }

            NativeSdk.PlayM4_SetDisplayBuf(_playPort, 1);

            if (!string.IsNullOrEmpty(_secretKey))
            {
                byte[] rawKey = Encoding.ASCII.GetBytes(_secretKey);
                byte[] pad16 = new byte[16];
                Buffer.BlockCopy(rawKey, 0, pad16, 0, Math.Min(rawKey.Length, 16));
                NativeSdk.PlayM4_SetSecretKey(_playPort, 1, pad16, 128);
            }

            NativeSdk.PlayM4_SetJpegQuality(75);
            _decCallbackRef = new NativeSdk.DecCBFun(OnDecodedFrame);
            NativeSdk.PlayM4_SetDecCallBackMend(_playPort, _decCallbackRef, IntPtr.Zero);

            if (!NativeSdk.PlayM4_Play(_playPort, IntPtr.Zero))
            {
                Console.Error.WriteLine("PlayM4_Play falhou.");
                _pipeBroken = true;
                return;
            }
            _playStarted = true;
            Interlocked.Exchange(ref _lastDecodedTicks, DateTime.UtcNow.Ticks);
            _playCtrlStartedOnce = true;

            for (int i = 0; i < _pendingRawChunks.Count; i++)
            {
                byte[] c = _pendingRawChunks[i];
                FeedPlayCtrl(c, c.Length);
            }
            _pendingRawChunks.Clear();
            _pendingRawBytes = 0;
        }

        private void FeedPlayCtrl(byte[] chunk, int count)
        {
            if (!_playStarted || _playPort < 0 || count <= 0) return;
            if (chunk.Length == count)
            {
                NativeSdk.PlayM4_InputData(_playPort, chunk, (uint)count);
            }
            else
            {
                byte[] exact = new byte[count];
                Buffer.BlockCopy(chunk, 0, exact, 0, count);
                NativeSdk.PlayM4_InputData(_playPort, exact, (uint)count);
            }
        }

        private void OnDecodedFrame(int nPort, IntPtr pBuf, int nSize, ref NativeSdk.FRAME_INFO pFrameInfo, IntPtr nUser, int nReserved2)
        {
            if (pFrameInfo.nWidth <= 0 || pFrameInfo.nHeight <= 0 || pFrameInfo.nType == 5)
            {
                return;
            }

            Interlocked.Increment(ref _decodedFrames);
            Interlocked.Exchange(ref _lastDecodedTicks, DateTime.UtcNow.Ticks);

            // nType == 3 is T_YV12 (Y + V + U planar 4:2:0)
            if (pFrameInfo.nType != 3 || pBuf == IntPtr.Zero)
            {
                return;
            }

            int w = pFrameInfo.nWidth;
            int h = pFrameInfo.nHeight;
            int needed = (w * h * 3) / 2;
            if (needed <= 0 || nSize < needed)
            {
                return;
            }

            int stamp = pFrameInfo.nStamp;
            if (_lastStamp >= 0 && stamp < _lastStamp && (_lastStamp - stamp) < 5000)
            {
                return;
            }
            _lastStamp = stamp;

            int nowTick = Environment.TickCount;
            if (_latestFrameSeq > 0 && unchecked(nowTick - _lastCaptureTick) < _captureIntervalMs)
            {
                return;
            }

            lock (_frameLock)
            {
                if (_latestYuv == null || _latestYuv.Length < needed)
                {
                    _latestYuv = new byte[needed];
                }
                Marshal.Copy(pBuf, _latestYuv, 0, needed);
                _latestYuvLen = needed;
                _latestWidth = w;
                _latestHeight = h;
                _latestFrameSeq++;
                _lastCaptureTick = nowTick;
            }
        }

        private void EnsureJpegEncoder()
        {
            if (_jpegStream == null)
            {
                _jpegStream = new MemoryStream(65536);
            }
            if (_jpegCodec == null)
            {
                ImageCodecInfo[] codecs = ImageCodecInfo.GetImageEncoders();
                for (int i = 0; i < codecs.Length; i++)
                {
                    if (string.Equals(codecs[i].MimeType, "image/jpeg", StringComparison.OrdinalIgnoreCase))
                    {
                        _jpegCodec = codecs[i];
                        break;
                    }
                }
            }
            if (_jpegParams == null)
            {
                _jpegParams = new EncoderParameters(1);
                _jpegParams.Param[0] = new EncoderParameter(System.Drawing.Imaging.Encoder.Quality, _jpegQuality);
            }
        }

        private void EncodeYv12ToJpeg(byte[] yuv, int w, int h)
        {
            EnsureJpegEncoder();
            if (_jpegCodec == null) return;

            bool half = _downscaleLarge && w > 640;
            int outW = half ? (w >> 1) : w;
            int outH = half ? (h >> 1) : h;

            if (_bmp == null || _bmpW != outW || _bmpH != outH)
            {
                if (_bmp != null)
                {
                    _bmp.Dispose();
                    _bmp = null;
                }
                _bmp = new Bitmap(outW, outH, PixelFormat.Format24bppRgb);
                _bmpW = outW;
                _bmpH = outH;
            }

            Rectangle rect = new Rectangle(0, 0, outW, outH);
            BitmapData bmpData = _bmp.LockBits(rect, ImageLockMode.WriteOnly, PixelFormat.Format24bppRgb);
            try
            {
                int stride = bmpData.Stride;
                int rgbSize = stride * outH;
                if (_rgbBuf == null || _rgbBuf.Length < rgbSize)
                {
                    _rgbBuf = new byte[rgbSize];
                }

                int yPlaneSize = w * h;
                int uvStride = w >> 1;
                int uvPlaneSize = uvStride * (h >> 1);
                int vOffset = yPlaneSize;
                int uOffset = yPlaneSize + uvPlaneSize;

                if (half)
                {
                    for (int y = 0; y < outH; y++)
                    {
                        int yRow = (y << 1) * w;
                        int uvRow = y * uvStride;
                        int dstRow = y * stride;

                        for (int x = 0; x < outW; x++)
                        {
                            int c = yuv[yRow + (x << 1)] - 16;
                            if (c < 0) c = 0;

                            int uvIdx = uvRow + x;
                            int e = yuv[vOffset + uvIdx] - 128;
                            int d = yuv[uOffset + uvIdx] - 128;

                            int c298 = 298 * c;
                            int r = (c298 + 409 * e + 128) >> 8;
                            int g = (c298 - 100 * d - 208 * e + 128) >> 8;
                            int b = (c298 + 516 * d + 128) >> 8;

                            if (r < 0) r = 0; else if (r > 255) r = 255;
                            if (g < 0) g = 0; else if (g > 255) g = 255;
                            if (b < 0) b = 0; else if (b > 255) b = 255;

                            int px = dstRow + x * 3;
                            _rgbBuf[px] = (byte)b;
                            _rgbBuf[px + 1] = (byte)g;
                            _rgbBuf[px + 2] = (byte)r;
                        }
                    }
                }
                else
                {
                    for (int y = 0; y < outH; y++)
                    {
                        int yRow = y * w;
                        int uvRow = (y >> 1) * uvStride;
                        int dstRow = y * stride;

                        for (int x = 0; x < outW; x++)
                        {
                            int c = yuv[yRow + x] - 16;
                            if (c < 0) c = 0;

                            int uvIdx = uvRow + (x >> 1);
                            int e = yuv[vOffset + uvIdx] - 128;
                            int d = yuv[uOffset + uvIdx] - 128;

                            int c298 = 298 * c;
                            int r = (c298 + 409 * e + 128) >> 8;
                            int g = (c298 - 100 * d - 208 * e + 128) >> 8;
                            int b = (c298 + 516 * d + 128) >> 8;

                            if (r < 0) r = 0; else if (r > 255) r = 255;
                            if (g < 0) g = 0; else if (g > 255) g = 255;
                            if (b < 0) b = 0; else if (b > 255) b = 255;

                            int px = dstRow + x * 3;
                            _rgbBuf[px] = (byte)b;
                            _rgbBuf[px + 1] = (byte)g;
                            _rgbBuf[px + 2] = (byte)r;
                        }
                    }
                }

                Marshal.Copy(_rgbBuf, 0, bmpData.Scan0, rgbSize);
            }
            finally
            {
                _bmp.UnlockBits(bmpData);
            }

            _jpegStream.SetLength(0);
            _jpegStream.Position = 0;
            _bmp.Save(_jpegStream, _jpegCodec, _jpegParams);

            int jpegLen = (int)_jpegStream.Length;
            if (jpegLen > 4)
            {
                WriteStdout(_jpegStream.GetBuffer(), 0, jpegLen);
            }
        }

        public void EmitJpegIfReady()
        {
            if (_pipeBroken || !_playStarted || _playPort < 0) return;

            int yuvLen = 0;
            int w = 0;
            int h = 0;
            long seq = 0;
            lock (_frameLock)
            {
                if (_latestFrameSeq > _lastEmittedSeq && _latestYuv != null && _latestWidth > 0 && _latestHeight > 0)
                {
                    yuvLen = _latestYuvLen;
                    w = _latestWidth;
                    h = _latestHeight;
                    seq = _latestFrameSeq;
                    if (_workYuv == null || _workYuv.Length < yuvLen)
                    {
                        _workYuv = new byte[yuvLen];
                    }
                    Buffer.BlockCopy(_latestYuv, 0, _workYuv, 0, yuvLen);
                }
            }

            if (seq > 0)
            {
                _lastEmittedSeq = seq;
                EncodeYv12ToJpeg(_workYuv, w, h);
                return;
            }

            // Fallback only if decoder never delivered YV12 frames via DecCBFun
            if (_latestFrameSeq == 0)
            {
                long current = Interlocked.Read(ref _decodedFrames);
                if (current <= _lastEmittedFrame) return;

                if (_fallbackJpegPtr == IntPtr.Zero)
                {
                    _fallbackJpegPtr = Marshal.AllocHGlobal((int)FallbackJpegBufSize);
                    _fallbackJpegBuf = new byte[FallbackJpegBufSize];
                }

                uint jpegSize = 0;
                if (NativeSdk.PlayM4_GetJPEG(_playPort, _fallbackJpegPtr, FallbackJpegBufSize, ref jpegSize) &&
                    jpegSize > 4 && jpegSize <= FallbackJpegBufSize)
                {
                    Marshal.Copy(_fallbackJpegPtr, _fallbackJpegBuf, 0, (int)jpegSize);
                    if (_fallbackJpegBuf[0] == 0xFF && _fallbackJpegBuf[1] == 0xD8)
                    {
                        _lastEmittedFrame = current;
                        WriteStdout(_fallbackJpegBuf, 0, (int)jpegSize);
                    }
                }
            }
        }

        public void DisposePlayCtrl()
        {
            lock (_lock)
            {
                if (_playPort >= 0)
                {
                    if (_playStarted)
                    {
                        try { NativeSdk.PlayM4_Stop(_playPort); } catch { }
                        _playStarted = false;
                    }
                    try { NativeSdk.PlayM4_CloseStream(_playPort); } catch { }
                    try { NativeSdk.PlayM4_FreePort(_playPort); } catch { }
                    _playPort = -1;
                }
                _decCallbackRef = null;
            }

            if (_bmp != null)
            {
                try { _bmp.Dispose(); } catch { }
                _bmp = null;
            }
            if (_jpegParams != null)
            {
                try { _jpegParams.Dispose(); } catch { }
                _jpegParams = null;
            }
            if (_jpegStream != null)
            {
                try { _jpegStream.Dispose(); } catch { }
                _jpegStream = null;
            }
            if (_fallbackJpegPtr != IntPtr.Zero)
            {
                try { Marshal.FreeHGlobal(_fallbackJpegPtr); } catch { }
                _fallbackJpegPtr = IntPtr.Zero;
            }
            _fallbackJpegBuf = null;
        }

        private void WriteStdout(byte[] buf, int offset, int count)
        {
            try
            {
                _stdout.Write(buf, offset, count);
                _stdout.Flush();
            }
            catch
            {
                _pipeBroken = true;
            }
        }
    }

    internal static class Program
    {
        private static NativeSdk.fRealDataCallBack_V30 _callbackRef;
        private static StreamExtractor _extractor;
        private static readonly ManualResetEventSlim _stopEvent = new ManualResetEventSlim(false);

        private static int Main(string[] args)
        {
            Dictionary<string, string> opts;
            bool isTest;
            bool isStream;
            if (!ParseArgs(args, out opts, out isTest, out isStream))
            {
                Console.Error.WriteLine("Uso: hikbridge --test|--stream --ip <ip> --port <porta> --user-b64 <b64> --pass-b64 <b64> [--channel 1] [--subtype 1] [--timeout 5000]");
                return 2;
            }

            if (isTest)
            {
                Console.OutputEncoding = new UTF8Encoding(false);
            }

            string ip = GetOpt(opts, "ip", "");
            int portInt = ParseInt(GetOpt(opts, "port", "8000"), 8000);
            string user = opts.ContainsKey("user-b64") ? DecodeBase64Url(opts["user-b64"]) : GetOpt(opts, "user", "admin");
            string pass = opts.ContainsKey("pass-b64") ? DecodeBase64Url(opts["pass-b64"]) : GetOpt(opts, "pass", "");
            int timeoutMs = Math.Max(1000, Math.Min(30000, ParseInt(GetOpt(opts, "timeout", "5000"), 5000)));
            int channel = Math.Max(1, Math.Min(256, ParseInt(GetOpt(opts, "channel", "1"), 1)));
            uint subtype = (uint)(ParseInt(GetOpt(opts, "subtype", "1"), 1) == 0 ? 0 : 1);
            bool forceMjpeg = opts.ContainsKey("mjpeg");
            string secretOverride = opts.ContainsKey("secret-b64") ? DecodeBase64Url(opts["secret-b64"]) : "";

            if (string.IsNullOrEmpty(ip) || portInt < 1 || portInt > 65535)
            {
                if (isTest)
                {
                    Console.WriteLine("{\"ok\":false,\"errorCode\":-1,\"message\":\"IP ou porta do DVR inválido.\"}");
                }
                else
                {
                    Console.Error.WriteLine("IP ou porta do DVR inválido.");
                }
                return 1;
            }

            if (isStream)
            {
                StartParentExitMonitor();
            }

            string sdkDir = FindSdkDirectory();
            if (string.IsNullOrEmpty(sdkDir))
            {
                string msg = "Bibliotecas Hikvision HCNetSDK.dll não encontradas (verifique resources/bin/hiksdk).";
                if (isTest)
                {
                    Console.WriteLine("{\"ok\":false,\"errorCode\":-2,\"message\":\"" + JsonEscape(msg) + "\"}");
                }
                else
                {
                    Console.Error.WriteLine(msg);
                }
                return 1;
            }

            ConfigureSdkEnvironment(sdkDir);

            if (!NativeSdk.NET_DVR_Init())
            {
                uint err = NativeSdk.NET_DVR_GetLastError();
                string msg = "Falha ao inicializar HCNetSDK (" + TranslateError(err) + ").";
                if (isTest)
                {
                    Console.WriteLine("{\"ok\":false,\"errorCode\":" + err + ",\"message\":\"" + JsonEscape(msg) + "\"}");
                }
                else
                {
                    Console.Error.WriteLine(msg);
                }
                return 1;
            }

            try
            {
                NativeSdk.NET_DVR_SetLogToFile(0, "", false);
                NativeSdk.NET_DVR_SetConnectTime((uint)timeoutMs, 1);
                NativeSdk.NET_DVR_SetReconnect(5000, 0);

                NativeSdk.NET_DVR_DEVICEINFO_V30 devInfo = new NativeSdk.NET_DVR_DEVICEINFO_V30();
                int userId = LoginDevice(ip, (ushort)portInt, user, pass, out devInfo);
                if (userId < 0)
                {
                    uint err = NativeSdk.NET_DVR_GetLastError();
                    string msg = string.Format("Falha ao conectar em {0}:{1} — {2} (código {3})", ip, portInt, TranslateError(err), err);
                    if (isTest)
                    {
                        Console.WriteLine("{\"ok\":false,\"errorCode\":" + err + ",\"message\":\"" + JsonEscape(msg) + "\"}");
                    }
                    else
                    {
                        Console.Error.WriteLine(msg);
                    }
                    return 1;
                }

                try
                {
                    int analogCount = devInfo.byChanNum;
                    int ipCount = devInfo.byIPChanNum + (devInfo.byHighDChanNum << 8);
                    int startChan = devInfo.byStartChan > 0 ? devInfo.byStartChan : 1;
                    int startDChan = devInfo.byStartDChan > 0 ? devInfo.byStartDChan : 33;
                    string serial = ExtractAscii(devInfo.sSerialNumber);

                    if (isTest)
                    {
                        List<int> activeAnalog;
                        List<int> activeIp;
                        List<ChannelInfo> channels;
                        string chSummary = FetchActiveChannelsSummary(userId, out activeAnalog, out activeIp, out channels);
                        string okMsg = BuildConnectedMessage(analogCount, ipCount) + chSummary;
                        Console.WriteLine(string.Format(
                            "{{\"ok\":true,\"analogChannels\":{0},\"ipChannels\":{1},\"startChan\":{2},\"startDChan\":{3},\"serial\":\"{4}\",\"activeAnalogChannels\":[{5}],\"activeIpChannels\":[{6}],\"channels\":[{7}],\"message\":\"{8}\"}}",
                            analogCount,
                            ipCount,
                            startChan,
                            startDChan,
                            JsonEscape(serial),
                            JoinIntCsv(activeAnalog),
                            JoinIntCsv(activeIp),
                            SerializeChannelsJson(channels),
                            JsonEscape(okMsg)
                        ));
                        return 0;
                    }

                    int sdkChannel = MapLogicalChannel(channel, devInfo);
                    string secretKey = !string.IsNullOrEmpty(secretOverride) ? secretOverride : TryFetchEzvizVerificationCode(userId);
                    return RunStream(userId, sdkChannel, subtype, forceMjpeg, secretKey);
                }
                finally
                {
                    NativeSdk.NET_DVR_Logout(userId);
                }
            }
            finally
            {
                NativeSdk.NET_DVR_Cleanup();
            }
        }

        private static int LoginDevice(string ip, ushort port, string user, string pass, out NativeSdk.NET_DVR_DEVICEINFO_V30 devInfo)
        {
            NativeSdk.NET_DVR_USER_LOGIN_INFO loginInfo = new NativeSdk.NET_DVR_USER_LOGIN_INFO();
            loginInfo.sDeviceAddress = ToFixedBytes(ip, 129);
            loginInfo.byUseTransport = 0;
            loginInfo.wPort = port;
            loginInfo.sUserName = ToFixedBytes(user, 64);
            loginInfo.sPassword = ToFixedBytes(pass, 64);
            loginInfo.cbLoginResult = IntPtr.Zero;
            loginInfo.pUser = IntPtr.Zero;
            loginInfo.bUseAsynLogin = 0;
            loginInfo.byProxyType = 0;
            loginInfo.byUseUTCTime = 0;
            loginInfo.byLoginMode = 2; // Self-adaptive (SDK / TLS / ISAPI)
            loginInfo.byHttps = 0;
            loginInfo.iProxyID = 0;
            loginInfo.byVerifyMode = 0;
            loginInfo.byRes3 = new byte[119];

            NativeSdk.NET_DVR_DEVICEINFO_V40 devInfo40 = new NativeSdk.NET_DVR_DEVICEINFO_V40();
            devInfo40.byRes2 = new byte[252];
            int userId = NativeSdk.NET_DVR_Login_V40(ref loginInfo, ref devInfo40);
            if (userId >= 0)
            {
                devInfo = devInfo40.struDeviceV30;
                return userId;
            }

            uint err = NativeSdk.NET_DVR_GetLastError();
            if (err == 17 || err == 29)
            {
                loginInfo.byLoginMode = 0;
                userId = NativeSdk.NET_DVR_Login_V40(ref loginInfo, ref devInfo40);
                if (userId >= 0)
                {
                    devInfo = devInfo40.struDeviceV30;
                    return userId;
                }
            }

            devInfo = new NativeSdk.NET_DVR_DEVICEINFO_V30();
            return -1;
        }

        private static byte[] ToFixedBytes(string text, int size)
        {
            byte[] buf = new byte[size];
            if (!string.IsNullOrEmpty(text))
            {
                byte[] src = Encoding.UTF8.GetBytes(text);
                int len = Math.Min(src.Length, size - 1);
                Buffer.BlockCopy(src, 0, buf, 0, len);
            }
            return buf;
        }

        private static string TryFetchIsapiXml(int userId, string path, int outBufSize)
        {
            NativeSdk.NET_DVR_XML_CONFIG_INPUT inp = new NativeSdk.NET_DVR_XML_CONFIG_INPUT();
            inp.dwSize = (uint)Marshal.SizeOf(typeof(NativeSdk.NET_DVR_XML_CONFIG_INPUT));
            inp.dwRecvTimeOut = 3000;
            inp.byRes = new byte[32];

            NativeSdk.NET_DVR_XML_CONFIG_OUTPUT outp = new NativeSdk.NET_DVR_XML_CONFIG_OUTPUT();
            outp.dwSize = (uint)Marshal.SizeOf(typeof(NativeSdk.NET_DVR_XML_CONFIG_OUTPUT));
            outp.byRes = new byte[32];

            byte[] urlBytes = Encoding.UTF8.GetBytes("GET " + path + "\0");
            inp.lpRequestUrl = Marshal.AllocHGlobal(urlBytes.Length);
            Marshal.Copy(urlBytes, 0, inp.lpRequestUrl, urlBytes.Length);
            inp.dwRequestUrlLen = (uint)(urlBytes.Length - 1);

            outp.dwOutBufferSize = (uint)outBufSize;
            outp.lpOutBuffer = Marshal.AllocHGlobal(outBufSize);
            outp.dwStatusSize = 4096;
            outp.lpStatusBuffer = Marshal.AllocHGlobal(4096);

            try
            {
                if (!NativeSdk.NET_DVR_STDXMLConfig(userId, ref inp, ref outp) || outp.dwReturnedXMLSize == 0)
                {
                    return "";
                }
                int len = (int)Math.Min(outp.dwReturnedXMLSize, outp.dwOutBufferSize);
                byte[] resp = new byte[len];
                Marshal.Copy(outp.lpOutBuffer, resp, 0, len);
                return Encoding.UTF8.GetString(resp);
            }
            catch
            {
                return "";
            }
            finally
            {
                if (inp.lpRequestUrl != IntPtr.Zero) Marshal.FreeHGlobal(inp.lpRequestUrl);
                if (outp.lpOutBuffer != IntPtr.Zero) Marshal.FreeHGlobal(outp.lpOutBuffer);
                if (outp.lpStatusBuffer != IntPtr.Zero) Marshal.FreeHGlobal(outp.lpStatusBuffer);
            }
        }

        private static string TryFetchEzvizVerificationCode(int userId)
        {
            string xml = TryFetchIsapiXml(userId, "/ISAPI/System/Network/EZVIZ", 32768);
            if (string.IsNullOrEmpty(xml)) return "";
            Match m = Regex.Match(xml, "<verificationCode>([^<]+)</verificationCode>", RegexOptions.IgnoreCase);
            return m.Success ? m.Groups[1].Value.Trim() : "";
        }

        private sealed class ChannelInfo
        {
            public int Id;
            public string Name;
            public string Type;
        }

        private static string FetchActiveChannelsSummary(int userId, out List<int> activeAnalog, out List<int> activeIp, out List<ChannelInfo> channels)
        {
            activeAnalog = new List<int>();
            activeIp = new List<int>();
            Dictionary<int, ChannelInfo> byId = new Dictionary<int, ChannelInfo>();

            bool hasAnalogInfo = false;
            string analogXml = TryFetchIsapiXml(userId, "/ISAPI/System/Video/inputs/channels", 65536);
            if (!string.IsNullOrEmpty(analogXml))
            {
                MatchCollection blocks = Regex.Matches(analogXml, "<VideoInputChannel[^>]*>([\\s\\S]*?)</VideoInputChannel>", RegexOptions.IgnoreCase);
                if (blocks.Count > 0) hasAnalogInfo = true;
                foreach (Match blk in blocks)
                {
                    string body = blk.Groups[1].Value;
                    Match idMatch = Regex.Match(body, "<id>(\\d+)</id>", RegexOptions.IgnoreCase);
                    if (!idMatch.Success) continue;

                    Match enabledMatch = Regex.Match(body, "<videoInputEnabled>([^<]+)</videoInputEnabled>", RegexOptions.IgnoreCase);
                    bool enabled = !enabledMatch.Success || !string.Equals(enabledMatch.Groups[1].Value.Trim(), "false", StringComparison.OrdinalIgnoreCase);

                    Match resMatch = Regex.Match(body, "<resDesc>([^<]+)</resDesc>", RegexOptions.IgnoreCase);
                    bool noVideo = resMatch.Success && string.Equals(resMatch.Groups[1].Value.Trim(), "NO VIDEO", StringComparison.OrdinalIgnoreCase);

                    int chId;
                    if (enabled && !noVideo && int.TryParse(idMatch.Groups[1].Value, out chId))
                    {
                        if (!activeAnalog.Contains(chId)) activeAnalog.Add(chId);
                        Match nameMatch = Regex.Match(body, "<name>([^<]*)</name>", RegexOptions.IgnoreCase);
                        string chName = nameMatch.Success ? nameMatch.Groups[1].Value.Trim() : "";
                        if (string.IsNullOrEmpty(chName)) chName = "Câmera " + chId;
                        byId[chId] = new ChannelInfo { Id = chId, Name = chName, Type = "analog" };
                    }
                }
                activeAnalog.Sort();
            }

            bool hasIpInfo = false;
            string proxyXml = TryFetchIsapiXml(userId, "/ISAPI/ContentMgmt/InputProxy/channels", 131072);
            if (!string.IsNullOrEmpty(proxyXml))
            {
                MatchCollection blocks = Regex.Matches(proxyXml, "<InputProxyChannel[^>]*>([\\s\\S]*?)</InputProxyChannel>", RegexOptions.IgnoreCase);
                if (blocks.Count > 0) hasIpInfo = true;
                foreach (Match blk in blocks)
                {
                    string body = blk.Groups[1].Value;
                    Match idMatch = Regex.Match(body, "<id>(\\d+)</id>", RegexOptions.IgnoreCase);
                    int chId;
                    if (idMatch.Success && int.TryParse(idMatch.Groups[1].Value, out chId))
                    {
                        if (!activeIp.Contains(chId)) activeIp.Add(chId);
                        if (!byId.ContainsKey(chId))
                        {
                            Match nameMatch = Regex.Match(body, "<name>([^<]*)</name>", RegexOptions.IgnoreCase);
                            Match ipMatch = Regex.Match(body, "<ipAddress>([^<]*)</ipAddress>", RegexOptions.IgnoreCase);
                            string rawName = nameMatch.Success ? nameMatch.Groups[1].Value.Trim() : "";
                            string ipAddr = ipMatch.Success ? ipMatch.Groups[1].Value.Trim() : "";
                            string chName = !string.IsNullOrEmpty(rawName)
                                ? rawName
                                : (!string.IsNullOrEmpty(ipAddr) ? ("IP " + ipAddr) : ("Câmera IP " + chId));
                            byId[chId] = new ChannelInfo { Id = chId, Name = chName, Type = "ip" };
                        }
                    }
                }
                activeIp.Sort();
            }

            channels = new List<ChannelInfo>(byId.Values);
            channels.Sort(delegate(ChannelInfo a, ChannelInfo b) { return a.Id.CompareTo(b.Id); });

            if (!hasAnalogInfo && !hasIpInfo) return "";

            List<string> parts = new List<string>();
            if (activeAnalog.Count > 0)
            {
                parts.Add("Analógicos " + FormatChannelList(activeAnalog));
            }
            if (activeIp.Count > 0)
            {
                string ipPart = "IP " + FormatChannelList(activeIp);
                if (hasAnalogInfo && activeAnalog.Count == 0)
                {
                    ipPart += " (analógicos desativados)";
                }
                parts.Add(ipPart);
            }
            else if (hasAnalogInfo && activeAnalog.Count == 0)
            {
                parts.Add("nenhum canal ativo detectado");
            }

            return parts.Count > 0 ? " | Canais ativos: " + string.Join(" | ", parts.ToArray()) : "";
        }

        private static string FormatChannelList(List<int> ids)
        {
            if (ids == null || ids.Count == 0) return "";
            if (ids.Count <= 6)
            {
                string[] strs = new string[ids.Count];
                for (int i = 0; i < ids.Count; i++) strs[i] = ids[i].ToString();
                return string.Join(", ", strs);
            }

            List<string> ranges = new List<string>();
            int start = ids[0];
            int prev = ids[0];
            for (int i = 1; i < ids.Count; i++)
            {
                int cur = ids[i];
                if (cur == prev + 1)
                {
                    prev = cur;
                    continue;
                }
                ranges.Add(start == prev ? start.ToString() : (start + "-" + prev));
                start = cur;
                prev = cur;
            }
            ranges.Add(start == prev ? start.ToString() : (start + "-" + prev));
            return string.Join(", ", ranges.ToArray());
        }

        private static string JoinIntCsv(List<int> ids)
        {
            if (ids == null || ids.Count == 0) return "";
            string[] strs = new string[ids.Count];
            for (int i = 0; i < ids.Count; i++) strs[i] = ids[i].ToString();
            return string.Join(",", strs);
        }

        private static string SerializeChannelsJson(List<ChannelInfo> channels)
        {
            if (channels == null || channels.Count == 0) return "";
            StringBuilder sb = new StringBuilder();
            for (int i = 0; i < channels.Count; i++)
            {
                if (i > 0) sb.Append(',');
                ChannelInfo ch = channels[i];
                sb.Append("{\"id\":");
                sb.Append(ch.Id);
                sb.Append(",\"name\":\"");
                sb.Append(JsonEscape(ch.Name));
                sb.Append("\",\"type\":\"");
                sb.Append(JsonEscape(ch.Type));
                sb.Append("\"}");
            }
            return sb.ToString();
        }

        private static int RunStream(int userId, int sdkChannel, uint subtype, bool forceMjpeg, string secretKey)
        {
            Console.CancelKeyPress += delegate(object sender, ConsoleCancelEventArgs e)
            {
                e.Cancel = true;
                _stopEvent.Set();
            };

            int captureIntervalMs = subtype == 0 ? 66 : 180;
            bool downscaleLarge = (subtype != 0);
            long jpegQuality = subtype == 0 ? 80L : 65L;
            Stream stdout = Console.OpenStandardOutput();
            _extractor = new StreamExtractor(stdout, forceMjpeg, secretKey, captureIntervalMs, downscaleLarge, jpegQuality);
            _callbackRef = new NativeSdk.fRealDataCallBack_V30(OnRealData);

            NativeSdk.NET_DVR_PREVIEWINFO preview = new NativeSdk.NET_DVR_PREVIEWINFO();
            preview.lChannel = sdkChannel;
            preview.dwStreamType = subtype;
            preview.dwLinkMode = 0; // TCP
            preview.hPlayWnd = IntPtr.Zero;
            preview.bBlocked = 1;
            preview.bPassbackRecord = 0;
            preview.byPreviewMode = 0;
            preview.byStreamID = new byte[32];
            preview.byProtoType = 0; // Private Hikvision SDK protocol
            preview.byRes = new byte[215];

            int realHandle = NativeSdk.NET_DVR_RealPlay_V40(userId, ref preview, _callbackRef, IntPtr.Zero);
            if (realHandle < 0)
            {
                uint err = NativeSdk.NET_DVR_GetLastError();
                Console.Error.WriteLine(string.Format("NET_DVR_RealPlay_V40 falhou no canal {0}: {1} (código {2})", sdkChannel, TranslateError(err), err));
                return 1;
            }

            int mjpegPollMs = subtype == 0 ? 30 : 60;

            try
            {
                if (subtype == 1)
                {
                    NativeSdk.NET_DVR_MakeKeyFrameSub(userId, sdkChannel);
                }
                else
                {
                    NativeSdk.NET_DVR_MakeKeyFrame(userId, sdkChannel);
                }

                while (!_stopEvent.IsSet && !_extractor.PipeBroken)
                {
                    if ((DateTime.UtcNow - _extractor.LastDataUtc).TotalSeconds > 20)
                    {
                        Console.Error.WriteLine("Sem dados de vídeo do DVR por mais de 20s; encerrando stream.");
                        break;
                    }
                    if (_extractor.IsMjpegMode && _extractor.PlayCtrlStarted &&
                        (DateTime.UtcNow - _extractor.LastDecodedUtc).TotalSeconds > 20)
                    {
                        Console.Error.WriteLine("Decodificador PlayCtrl travado por mais de 20s; encerrando stream.");
                        break;
                    }
                    if (_extractor.IsMjpegMode)
                    {
                        _extractor.EmitJpegIfReady();
                        _stopEvent.Wait(mjpegPollMs);
                    }
                    else
                    {
                        _stopEvent.Wait(100);
                    }
                }
                return 0;
            }
            finally
            {
                System.Threading.Timer exitWatchdog = new System.Threading.Timer(delegate(object state)
                {
                    Environment.Exit(0);
                }, null, 1500, Timeout.Infinite);
                try
                {
                    NativeSdk.NET_DVR_StopRealPlay(realHandle);
                    _extractor.DisposePlayCtrl();
                    _callbackRef = null;
                }
                finally
                {
                    exitWatchdog.Dispose();
                }
            }
        }

        private static void OnRealData(int lRealHandle, uint dwDataType, IntPtr pBuffer, uint dwBufSize, IntPtr pUser)
        {
            if (_extractor == null || _extractor.PipeBroken || pBuffer == IntPtr.Zero || dwBufSize == 0)
            {
                return;
            }

            if (dwDataType == NativeSdk.NET_DVR_SYSHEAD)
            {
                int size = (int)dwBufSize;
                byte[] copy = new byte[size];
                Marshal.Copy(pBuffer, copy, 0, size);
                _extractor.SetSysHead(copy);
                return;
            }

            if (dwDataType == NativeSdk.NET_DVR_STREAMDATA)
            {
                int size = (int)dwBufSize;
                byte[] copy = new byte[size];
                Marshal.Copy(pBuffer, copy, 0, size);
                _extractor.Push(copy, size);
            }
        }

        private static int MapLogicalChannel(int logicalChannel, NativeSdk.NET_DVR_DEVICEINFO_V30 devInfo)
        {
            int analogCount = devInfo.byChanNum;
            int startChan = devInfo.byStartChan > 0 ? devInfo.byStartChan : 1;
            int startDChan = devInfo.byStartDChan > 0 ? devInfo.byStartDChan : 33;

            if (analogCount > 0)
            {
                if (logicalChannel <= analogCount)
                {
                    return startChan + (logicalChannel - 1);
                }
                return startDChan + (logicalChannel - analogCount - 1);
            }
            return startDChan + (logicalChannel - 1);
        }

        private static string FindSdkDirectory()
        {
            string baseDir = AppDomain.CurrentDomain.BaseDirectory;
            string[] candidates = new string[]
            {
                Path.Combine(baseDir, "hiksdk"),
                baseDir,
                @"C:\Program Files (x86)\iVMS-4200 Site\iVMS-4200 Client\Client",
                @"C:\Program Files\iVMS-4200 Station\iVMS-4200\iVMS-4200 Client"
            };

            foreach (string dir in candidates)
            {
                if (!string.IsNullOrEmpty(dir) && File.Exists(Path.Combine(dir, "HCNetSDK.dll")))
                {
                    return dir;
                }
            }
            return null;
        }

        private static void ConfigureSdkEnvironment(string sdkDir)
        {
            NativeSdk.SetDllDirectory(sdkDir);
            string comDir = Path.Combine(sdkDir, "HCNetSDKCom");
            string currentPath = Environment.GetEnvironmentVariable("PATH") ?? "";
            Environment.SetEnvironmentVariable("PATH", sdkDir + ";" + comDir + ";" + currentPath);

            try
            {
                byte[] pathBytes = Encoding.Default.GetBytes(sdkDir);
                NativeSdk.NET_DVR_LOCAL_SDK_PATH cfg = new NativeSdk.NET_DVR_LOCAL_SDK_PATH();
                cfg.sPath = new byte[256];
                cfg.byRes = new byte[128];
                int copyLen = Math.Min(pathBytes.Length, 255);
                Buffer.BlockCopy(pathBytes, 0, cfg.sPath, 0, copyLen);
                NativeSdk.NET_DVR_SetSDKInitCfg(NativeSdk.NET_SDK_INIT_CFG_SDK_PATH, ref cfg);
            }
            catch
            {
                // Non-fatal if older DLL ignores SetSDKInitCfg
            }
        }

        private static uint FindParentProcessId(uint currentPid)
        {
            IntPtr snapshot = NativeSdk.CreateToolhelp32Snapshot(NativeSdk.TH32CS_SNAPPROCESS, 0);
            if (snapshot == IntPtr.Zero || snapshot == new IntPtr(-1))
            {
                return 0;
            }
            try
            {
                NativeSdk.PROCESSENTRY32 entry = new NativeSdk.PROCESSENTRY32();
                entry.dwSize = (uint)Marshal.SizeOf(typeof(NativeSdk.PROCESSENTRY32));
                if (NativeSdk.Process32First(snapshot, ref entry))
                {
                    do
                    {
                        if (entry.th32ProcessID == currentPid)
                        {
                            return entry.th32ParentProcessID;
                        }
                    }
                    while (NativeSdk.Process32Next(snapshot, ref entry));
                }
            }
            catch
            {
                // Ignore snapshot lookup failure
            }
            finally
            {
                NativeSdk.CloseHandle(snapshot);
            }
            return 0;
        }

        private static void StartParentExitMonitor()
        {
            try
            {
                uint currentPid = (uint)Process.GetCurrentProcess().Id;
                uint parentPid = FindParentProcessId(currentPid);
                if (parentPid == 0 || parentPid == currentPid)
                {
                    return;
                }

                IntPtr hParent = NativeSdk.OpenProcess(NativeSdk.SYNCHRONIZE, false, parentPid);
                if (hParent == IntPtr.Zero)
                {
                    return;
                }

                Thread watcher = new Thread(delegate()
                {
                    try
                    {
                        NativeSdk.WaitForSingleObject(hParent, NativeSdk.INFINITE);
                    }
                    finally
                    {
                        NativeSdk.CloseHandle(hParent);
                    }
                    _stopEvent.Set();
                    Thread.Sleep(1500);
                    Environment.Exit(0);
                });
                watcher.IsBackground = true;
                watcher.Start();
            }
            catch
            {
                // Non-fatal if parent monitor cannot be attached
            }
        }

        private static string BuildConnectedMessage(int analogCount, int ipCount)
        {
            List<string> parts = new List<string>();
            if (analogCount > 0) parts.Add(analogCount + " analógicos");
            if (ipCount > 0) parts.Add(ipCount + " IP");
            string chInfo = parts.Count > 0 ? string.Join(" + ", parts.ToArray()) : "canais detectados";
            return "DVR Hikvision conectado via SDK! (" + chInfo + ")";
        }

        private static string TranslateError(uint code)
        {
            switch (code)
            {
                case 1: return "Usuário ou senha incorretos";
                case 2: return "Sem permissão de visualização remota no DVR (verifique permissões do usuário)";
                case 4: return "Número de canal inválido ou canal sem câmera";
                case 5: return "Limite de conexões simultâneas no DVR excedido";
                case 7: return "Falha de rede / tempo esgotado conectando ao DVR";
                case 8: return "Falha ao enviar dados ao DVR";
                case 9: return "Falha ao receber dados do DVR";
                case 10: return "Tempo esgotado aguardando resposta do DVR";
                case 17: return "Parâmetro inválido";
                case 29: return "Operação falhou no dispositivo";
                case 47: return "Usuário bloqueado ou sem permissão";
                case 52: return "Máximo de usuários logados no DVR";
                case 152: return "Usuário bloqueado por tentativas inválidas";
                case 155: return "Versão de protocolo de login não suportada pelo DVR";
                default: return "Erro Hikvision SDK";
            }
        }

        private static bool ParseArgs(string[] args, out Dictionary<string, string> opts, out bool isTest, out bool isStream)
        {
            opts = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            isTest = false;
            isStream = false;

            for (int i = 0; i < args.Length; i++)
            {
                string a = args[i];
                if (a == "--test")
                {
                    isTest = true;
                    continue;
                }
                if (a == "--stream")
                {
                    isStream = true;
                    continue;
                }
                if (a == "--mjpeg")
                {
                    opts["mjpeg"] = "1";
                    continue;
                }
                if (a.StartsWith("--") && i + 1 < args.Length)
                {
                    opts[a.Substring(2)] = args[++i];
                }
            }
            return isTest ^ isStream;
        }

        private static string GetOpt(Dictionary<string, string> opts, string key, string fallback)
        {
            string val;
            return opts.TryGetValue(key, out val) ? val : fallback;
        }

        private static int ParseInt(string val, int fallback)
        {
            int n;
            return int.TryParse(val, out n) ? n : fallback;
        }

        private static string DecodeBase64Url(string input)
        {
            if (string.IsNullOrEmpty(input)) return "";
            string padded = input.Replace('-', '+').Replace('_', '/');
            int mod = padded.Length % 4;
            if (mod == 2) padded += "==";
            else if (mod == 3) padded += "=";
            byte[] bytes = Convert.FromBase64String(padded);
            return Encoding.UTF8.GetString(bytes);
        }

        private static string ExtractAscii(byte[] raw)
        {
            if (raw == null || raw.Length == 0) return "";
            int end = Array.IndexOf(raw, (byte)0);
            if (end < 0) end = raw.Length;
            return Encoding.ASCII.GetString(raw, 0, end).Trim();
        }

        private static string JsonEscape(string s)
        {
            if (string.IsNullOrEmpty(s)) return "";
            StringBuilder sb = new StringBuilder(s.Length);
            for (int i = 0; i < s.Length; i++)
            {
                char ch = s[i];
                if (ch == '\\') sb.Append("\\\\");
                else if (ch == '"') sb.Append("\\\"");
                else if (ch == '\r' || ch == '\n' || ch == '\t') sb.Append(' ');
                else if (ch < ' ') sb.Append(' ');
                else sb.Append(ch);
            }
            return sb.ToString();
        }
    }
}
