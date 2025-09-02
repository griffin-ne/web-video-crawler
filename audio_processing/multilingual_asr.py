#!/usr/bin/env python3
# -*- coding: utf-8 -*-

import os
import sys
import malaya_speech
import librosa
import soundfile as sf
import numpy as np
from pathlib import Path

def load_multilingual_whisper_model():
    """加载多语种Whisper模型"""
    try:
        print("正在加载多语种Whisper模型...")
        # 使用malaya-speech的ASR模型
        model = malaya_speech.stt.huggingface(model='mesolitica/whisper-base-ms-en')
        print("多语种Whisper模型加载成功！")
        return model
    except Exception as e:
        print(f"加载模型失败: {e}")
        return None

def transcribe_audio(model, audio_file):
    """使用多语种模型转录音频"""
    try:
        print(f"正在转录音频文件: {audio_file}")
        
        # 读取音频文件
        audio, sr = librosa.load(audio_file, sr=16000)
        
        # 进行ASR转录
        result = model.predict([audio])
        
        if result and len(result) > 0:
            transcript = result[0]
            print(f"转录结果: {transcript}")
            return transcript
        else:
            print("转录结果为空")
            return ""
            
    except Exception as e:
        print(f"转录音频文件 {audio_file} 时出错: {e}")
        return ""

def save_transcript(transcript, output_file):
    """保存转录结果到文件"""
    try:
        with open(output_file, 'w', encoding='utf-8') as f:
            f.write(transcript)
        print(f"转录结果已保存到: {output_file}")
    except Exception as e:
        print(f"保存转录结果时出错: {e}")

def main():
    # 设置音频文件路径
    audio_files = [
        "vocals.wav",  # 降噪后的音频文件
        "male_dating_tips.wav"  # 原始音频文件
    ]
    
    # 加载多语种模型
    model = load_multilingual_whisper_model()
    if model is None:
        print("无法加载模型，退出程序")
        return
    
    # 处理每个音频文件
    for audio_file in audio_files:
        if os.path.exists(audio_file):
            print(f"\n处理音频文件: {audio_file}")
            
            # 转录音频
            transcript = transcribe_audio(model, audio_file)
            
            if transcript:
                # 保存转录结果
                output_file = f"{Path(audio_file).stem}_multilingual_transcript.txt"
                save_transcript(transcript, output_file)
            else:
                print(f"音频文件 {audio_file} 转录失败")
        else:
            print(f"音频文件 {audio_file} 不存在，跳过")

if __name__ == "__main__":
    main()
